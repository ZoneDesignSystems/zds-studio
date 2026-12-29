//! Writing tables of shapes to files that other programs open.

use crate::{share::process, 
    crs::Crs,
    error::{Error, input},
    geometry::{Shape, bounds, to_gpkg, to_wkb},
    geopackage,
    table::{Column, Value},
};
use arrow_array::{ArrayRef, BinaryArray, Float64Array, Int64Array, RecordBatch, StringArray};
use parquet::{arrow::{ArrowWriter, arrow_writer::ArrowWriterOptions}, basic::Compression, file::{metadata::KeyValue, properties::WriterProperties}};
use rusqlite::{params_from_iter, types::Value as Cell};
use shapefile::{
    PolygonRing,
    dbase::{FieldName, FieldValue, Record, TableWriterBuilder, encoding::EncodingRs},
};
use std::{collections::HashSet, fs, path::Path, sync::Arc};

/// Files that make up a shapefile here, besides the `.shp` itself.
const COMPANIONS: [&str; 4] = ["shx", "dbf", "prj", "cpg"];

/// Rows with a shape each.
pub(crate) struct Table<'a> {
    /// Name of the layer, where the format has one.
    pub name: &'a str,
    pub shapes: &'a [Shape],
    pub columns: Vec<Column>,
    pub crs: Option<&'a Crs>,
}

impl Table<'_> {
    /// Writes the format that the file name asks for, replacing any such file
    /// only once the new one is complete.
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let write: fn(&Self, &Path) -> Result<(), Error> = match kind.as_str() {
            "csv" => Self::write_csv,
            "gpkg" => Self::write_gpkg,
            "shp" => Self::write_shp,
            "parquet" | "geoparquet" => Self::write_parquet,
            _ => return input("results can be saved as .gpkg, .shp, .parquet or .csv files"),
        };
        if kind == "shp" && ["sbn", "sbx", "qix"].iter().any(|e| path.with_extension(e).exists()) {
            return input("the shapefile there has an index that would no longer fit; choose another name");
        }
        let path = std::path::absolute(path)?;
        let name = path.file_name().unwrap_or_default();
        let folder = path.with_file_name(format!(".zds-export-{}", process()));
        fs::create_dir(&folder)?;
        let done = (|| {
            let draft = folder.join(name);
            write(self, &draft)?;
            if kind == "shp" {
                for extension in COMPANIONS {
                    let (from, to) = (draft.with_extension(extension), path.with_extension(extension));
                    if from.exists() {
                        fs::rename(from, to)?;
                    } else if to.exists() {
                        // Left by the file being replaced; it would describe this one wrongly.
                        fs::remove_file(to)?;
                    }
                }
            }
            Ok(fs::rename(draft, &path)?)
        })();
        let _ = fs::remove_dir_all(&folder);
        done
    }

    fn rows(&self) -> impl Iterator<Item = Vec<&Value>> {
        (0..self.columns.first().map_or(0, |c| c.values.len())).map(|row| self.columns.iter().map(|c| &c.values[row]).collect())
    }

    fn write_csv(&self, path: &Path) -> Result<(), Error> {
        let bad = |e: csv::Error| Error::Input(format!("the CSV could not be written: {e}"));
        let mut writer = csv::Writer::from_path(path).map_err(bad)?;
        writer.write_record(self.columns.iter().map(|c| &c.name)).map_err(bad)?;
        for row in self.rows() {
            writer.write_record(row.iter().map(|v| v.text().unwrap_or_default())).map_err(bad)?;
        }
        Ok(writer.flush()?)
    }

    fn write_gpkg(&self, path: &Path) -> Result<(), Error> {
        let mut db = geopackage::create(path)?;
        let tx = db.transaction()?;
        let names = unique(&self.columns, usize::MAX);
        let columns: Vec<_> =
            names.iter().zip(&self.columns).map(|(n, c)| format!("\"{}\" {}", n.replace('"', "\"\""), Kind::of(c).sql())).collect();
        let srs = geopackage::add_layer(&tx, self.name, &columns.join(", "), self.crs, bounds(self.shapes))?;
        {
            let marks = ", ?".repeat(columns.len());
            let mut insert = tx.prepare(&format!("INSERT INTO {} VALUES (NULL, ?{marks})", self.name))?;
            for (shape, row) in self.shapes.iter().zip(self.rows()) {
                let cells = row.into_iter().map(|v| match v {
                    Value::Missing => Cell::Null,
                    Value::Integer(v) => Cell::Integer(*v),
                    Value::Number(v) => Cell::Real(*v),
                    Value::Text(s) => Cell::Text(s.clone()),
                });
                insert.execute(params_from_iter(std::iter::once(Cell::Blob(to_gpkg(shape, srs))).chain(cells)))?;
            }
        }
        tx.commit()?;
        db.close().map_err(|(_, e)| e.into())
    }

    fn write_shp(&self, path: &Path) -> Result<(), Error> {
        let names = unique(&self.columns, 10);
        let mut table = TableWriterBuilder::with_encoding(EncodingRs::from(encoding_rs::UTF_8));
        for (name, column) in names.iter().zip(&self.columns) {
            let field = FieldName::try_from(name.as_str()).expect("at most ten bytes");
            table = match Kind::of(column) {
                Kind::Text => {
                    let longest = column.values.iter().filter_map(Value::text).map(|t| t.len()).max().unwrap_or(1);
                    let Ok(length @ ..=254) = u8::try_from(longest) else {
                        return input(format!("{name} has text too long for a shapefile; choose another format"));
                    };
                    table.add_character_field(field, length)
                }
                Kind::Integer => table.add_numeric_field(field, 18, 0),
                Kind::Number => table.add_numeric_field(field, 24, 8),
            };
        }
        let mut writer = shapefile::Writer::from_path(path, table)?;
        for (shape, row) in self.shapes.iter().zip(self.rows()) {
            let mut record = Record::default();
            for (name, value) in names.iter().zip(row) {
                let value = match value {
                    Value::Text(s) => FieldValue::Character(Some(s.clone())),
                    other => FieldValue::Numeric(other.number()),
                };
                record.insert(name.clone(), value);
            }
            let rings = shape.iter().flat_map(|polygon| {
                polygon.iter().enumerate().map(|(i, ring)| {
                    let points = ring.iter().map(|p| shapefile::Point::new(p[0], p[1])).collect();
                    if i == 0 { PolygonRing::Outer(points) } else { PolygonRing::Inner(points) }
                })
            });
            writer.write_shape_and_record(&shapefile::Polygon::with_rings(rings.collect()), &record)?;
        }
        drop(writer);
        if let Some(crs) = self.crs {
            fs::write(path.with_extension("prj"), &crs.wkt)?;
        }
        Ok(fs::write(path.with_extension("cpg"), "UTF-8")?)
    }

    fn write_parquet(&self, path: &Path) -> Result<(), Error> {
        let bad = |e: &dyn std::fmt::Display| Error::Input(format!("the GeoParquet file could not be written: {e}"));
        // Null means unknown; leaving it out would mean longitude and latitude.
        let crs = match self.crs {
            None => serde_json::Value::Null,
            Some(crs) => match crs.to_projjson() {
                Some(json) => json,
                None => {
                    return input(format!("GeoParquet files cannot describe {} yet; choose GeoPackage or shapefile", crs.label()));
                }
            },
        };
        let geo = serde_json::json!({
            "version": "1.1.0",
            "primary_column": "geometry",
            "columns": { "geometry": {
                "encoding": "WKB", "geometry_types": ["MultiPolygon"], "crs": crs,
                "orientation": "counterclockwise", "bbox": bounds(self.shapes),
            }},
        });
        let names = unique(&self.columns, usize::MAX);
        let mut arrays: Vec<(String, ArrayRef)> = Vec::new();
        for (name, column) in names.into_iter().zip(&self.columns) {
            let values = column.values.iter();
            let array: ArrayRef = match Kind::of(column) {
                Kind::Text => Arc::new(values.map(Value::text).collect::<StringArray>()),
                Kind::Integer => {
                    Arc::new(values.map(|v| if let Value::Integer(v) = v { Some(*v) } else { None }).collect::<Int64Array>())
                }
                Kind::Number => Arc::new(values.map(Value::number).collect::<Float64Array>()),
            };
            arrays.push((name, array));
        }
        arrays.push(("geometry".into(), Arc::new(BinaryArray::from_iter_values(self.shapes.iter().map(to_wkb)))));
        let batch = RecordBatch::try_from_iter(arrays).map_err(|e| bad(&e))?;
        let settings = WriterProperties::builder()
            .set_compression(Compression::ZSTD(Default::default()))
            .set_key_value_metadata(Some(vec![KeyValue::new("geo".into(), geo.to_string())]))
            .build();
        // Arrow's own copy of the schema would hide "geo" from some readers,
        // GeoPandas among them.
        let options = ArrowWriterOptions::new().with_properties(settings).with_skip_arrow_metadata(true);
        let mut writer = ArrowWriter::try_new_with_options(fs::File::create(path)?, batch.schema(), options).map_err(|e| bad(&e))?;
        writer.write(&batch).map_err(|e| bad(&e))?;
        writer.close().map_err(|e| bad(&e))?;
        Ok(())
    }
}

enum Kind {
    Text,
    Integer,
    Number,
}

impl Kind {
    fn of(column: &Column) -> Self {
        let has = |test: fn(&Value) -> bool| column.values.iter().any(test);
        if has(|v| matches!(v, Value::Text(_))) {
            Kind::Text
        } else if has(|v| matches!(v, Value::Number(_))) {
            Kind::Number
        } else {
            Kind::Integer
        }
    }

    fn sql(&self) -> &'static str {
        match self {
            Kind::Text => "TEXT",
            Kind::Integer => "INTEGER",
            Kind::Number => "DOUBLE",
        }
    }
}

/// Column names of at most `longest` bytes that differ from each other and from
/// those the formats use, whatever the case of their letters.
fn unique(columns: &[Column], longest: usize) -> Vec<String> {
    let mut taken: HashSet<String> = ["fid", "geom", "geometry"].map(String::from).into();
    let cut = |name: &str, length: usize| {
        let end = (0..=length.min(name.len())).rev().find(|&i| name.is_char_boundary(i)).unwrap_or(0);
        name[..end].to_owned()
    };
    let mut names = Vec::new();
    for column in columns {
        let mut name = cut(&column.name, longest);
        let mut n = 1;
        while !taken.insert(name.to_lowercase()) {
            n += 1;
            let ending = format!("_{n}");
            name = cut(&column.name, longest - ending.len()) + &ending;
        }
        names.push(name);
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cut_and_kept_apart() {
        let columns = ["ZoneID", "geom", "population_men", "population_women", "ΠΛΗΘΥΣΜΟΣ"]
            .map(|n| Column { name: n.into(), values: vec![] });
        assert_eq!(unique(&columns, 10), ["ZoneID", "geom_2", "population", "populati_2", "ΠΛΗΘΥ"]);
        assert_eq!(unique(&columns, usize::MAX)[2], "population_men");
    }
}
