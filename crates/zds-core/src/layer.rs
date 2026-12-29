//! Areal units read from a map file.

use crate::{
    crs::Crs,
    error::{Error, input},
    flows::Flow,
    geometry::{Ring, Shape, assemble, from_wkb},
    table::{Column, Value, column},
};
use arrow_array::{Array, RecordBatch, cast::AsArray, types::{Float64Type, Int64Type}};
use arrow_cast::{can_cast_types, cast};
use arrow_schema::DataType;
use encoding_rs::Encoding;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shapefile::dbase::{FieldValue, ReaderBuilder, encoding::EncodingRs};
use std::{collections::HashSet, fs, path::Path};

#[derive(Debug, Clone, Default)]
pub struct ReadOptions {
    /// Field that identifies each unit; without it, units are numbered from 1.
    pub id_field: Option<String>,
    /// Text encoding of a shapefile's attributes, such as `windows-1253`, for
    /// files that do not declare one.
    pub encoding: Option<String>,
    /// Replaces the coordinate system given in the file.
    pub crs: Option<Crs>,
    /// Leaves out all other units.
    pub only: Option<Only>,
}

/// Which units of a map to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Only {
    pub field: String,
    /// Values to keep, whatever their capitals. `E*` keeps all that begin with E.
    pub values: Vec<String>,
}

impl Only {
    fn keeps(&self, value: &Value) -> bool {
        let Some(text) = value.text().map(|t| t.to_lowercase()) else { return false };
        self.values.iter().map(|v| v.trim().to_lowercase()).any(|v| match v.strip_suffix('*') {
            Some(start) => text.starts_with(start),
            None => text == v,
        })
    }
}

impl std::fmt::Display for Only {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} is {}", self.field, self.values.join(" or "))
    }
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub ids: Vec<String>,
    pub shapes: Vec<Shape>,
    pub columns: Vec<Column>,
    pub crs: Option<Crs>,
    /// Sets of flows between the areas, by name. Only those that the goals of a
    /// design need are read from a project.
    pub flows: Vec<(String, Vec<Flow>)>,
}

impl Layer {
    /// Reads a polygon shapefile (`.shp`), GeoJSON (`.geojson`) or GeoParquet file (`.parquet`).
    pub fn read(path: &Path, options: &ReadOptions) -> Result<Self, Error> {
        let (mut shapes, mut columns, crs) = match extension(path).as_str() {
            "shp" => read_shapefile(path, options.encoding.as_deref())?,
            "parquet" | "geoparquet" => read_geoparquet(path)?,
            "geojson" | "json" => crate::geojson::read(path)?,
            _ => return input("maps can be read from .shp, .geojson and .parquet files"),
        };
        if shapes.is_empty() {
            return input("the map has no units");
        }
        if let Some(only) = &options.only {
            let kept: Vec<bool> = column(&columns, &only.field)?.values.iter().map(|v| only.keeps(v)).collect();
            if !kept.contains(&true) {
                return input(format!("no unit is left where {only}"));
            }
            let mut next = kept.iter();
            shapes.retain(|_| *next.next().expect("one for each unit"));
            for column in &mut columns {
                let mut next = kept.iter();
                column.values.retain(|_| *next.next().expect("one for each unit"));
            }
        }
        let ids = match &options.id_field {
            None => (1..=shapes.len()).map(|n| n.to_string()).collect(),
            Some(name) => column(&columns, name)?
                .values
                .iter()
                .enumerate()
                .map(|(row, v)| v.text().ok_or_else(|| Error::Input(format!("row {} has no value for {name}", row + 1))))
                .collect::<Result<Vec<_>, _>>()?,
        };
        let mut seen = HashSet::new();
        if let Some(id) = ids.iter().find(|id| !seen.insert(id.as_str())) {
            return input(format!("identifier {id} appears more than once"));
        }
        Ok(Self { ids, shapes, columns, crs: options.crs.clone().or(crs), flows: vec![] })
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// All rings of each unit, for building contiguity.
    pub fn rings(&self) -> Vec<Vec<Ring>> {
        self.shapes.iter().map(|shape| shape.concat()).collect()
    }

    /// A numeric attribute for every unit. Missing values are an error, never 0.
    pub fn numbers(&self, name: &str) -> Result<Vec<f64>, Error> {
        column(&self.columns, name)?
            .values
            .iter()
            .zip(&self.ids)
            .map(|(v, id)| v.number().ok_or_else(|| Error::Input(format!("unit {id} has no numeric value for {name}"))))
            .collect()
    }
}

/// Whether a file name is one that [`Layer::read`] accepts.
pub fn is_map(path: &Path) -> bool {
    matches!(extension(path).as_str(), "shp" | "parquet" | "geoparquet" | "geojson" | "json")
}

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// SHA-256 of a source file, including the attributes of a shapefile.
pub fn fingerprint(path: &Path) -> Result<String, Error> {
    let mut hash = Sha256::new();
    hash.update(fs::read(path)?);
    if extension(path) == "shp" {
        hash.update(fs::read(path.with_extension("dbf"))?);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) type Parts = (Vec<Shape>, Vec<Column>, Option<Crs>);

fn read_shapefile(path: &Path, encoding: Option<&str>) -> Result<Parts, Error> {
    let mut builder = ReaderBuilder::new();
    if let Some(name) = encoding {
        match find_encoding(name) {
            Some(found) => builder = builder.with_encoding(found),
            None => return input(format!("unknown text encoding {name}")),
        }
    } else if let Some(found) = fs::read_to_string(path.with_extension("cpg")).ok().and_then(|s| find_encoding(&s)) {
        builder = builder.with_encoding(found);
    }
    let table = builder.open(path.with_extension("dbf")).map_err(shapefile::Error::DbaseError)?;
    let mut columns: Vec<Column> =
        table.fields().iter().map(|f| Column { name: f.name().to_owned(), values: Vec::new() }).collect();
    let mut reader = shapefile::Reader::new(shapefile::ShapeReader::from_path(path)?, table);
    let mut shapes = Vec::new();
    for (row, item) in reader.iter_shapes_and_records().enumerate() {
        let (shape, record) = item?;
        shapes.push(match shape {
            shapefile::Shape::Polygon(p) => polygons(p.rings(), |p| [p.x, p.y]),
            shapefile::Shape::PolygonM(p) => polygons(p.rings(), |p| [p.x, p.y]),
            shapefile::Shape::PolygonZ(p) => polygons(p.rings(), |p| [p.x, p.y]),
            other => return input(format!("row {} is not a polygon ({})", row + 1, other.shapetype())),
        });
        for column in &mut columns {
            let value = record.get(&column.name).map_or(Value::Missing, dbase_value);
            if matches!(&value, Value::Text(s) if s.contains('\u{fffd}')) {
                return input(format!(
                    "the text in {} is not readable; give its encoding, for example windows-1253 for Greek",
                    column.name
                ));
            }
            column.values.push(value);
        }
    }
    let crs = fs::read_to_string(path.with_extension("prj")).ok().map(|wkt| Crs::from_wkt(&wkt));
    Ok((shapes, columns, crs))
}

/// Accepts standard names such as `windows-1253`, and the looser forms found
/// in `.cpg` files, such as `1253`, `ANSI 1253` and `88597`.
fn find_encoding(name: &str) -> Option<EncodingRs> {
    let name = name.trim_start_matches('\u{feff}').trim();
    let digits: String = name.chars().filter(char::is_ascii_digit).collect();
    let by_number = || match (digits.as_str(), digits.strip_prefix("8859")) {
        ("", _) => None,
        ("65001", _) => Some(encoding_rs::UTF_8),
        (_, Some(part)) => Encoding::for_label(format!("iso-8859-{part}").as_bytes()),
        _ => Encoding::for_label(format!("windows-{digits}").as_bytes()),
    };
    Encoding::for_label(name.as_bytes()).or_else(by_number).map(EncodingRs::from)
}

fn polygons<P>(rings: &[shapefile::PolygonRing<P>], xy: impl Fn(&P) -> [f64; 2]) -> Shape {
    let (mut outers, mut holes) = (Vec::new(), Vec::new());
    for ring in rings {
        let points = ring.points().iter().map(&xy).collect();
        match ring {
            shapefile::PolygonRing::Outer(_) => outers.push(points),
            shapefile::PolygonRing::Inner(_) => holes.push(points),
        }
    }
    assemble(outers, holes)
}

fn dbase_value(value: &FieldValue) -> Value {
    let number = |v: Option<f64>| v.map_or(Value::Missing, Value::Number);
    match value {
        FieldValue::Numeric(v) => number(*v),
        FieldValue::Float(v) => number(v.map(f64::from)),
        FieldValue::Double(v) | FieldValue::Currency(v) => Value::Number(*v),
        FieldValue::Integer(v) => Value::Integer(i64::from(*v)),
        FieldValue::Logical(v) => v.map_or(Value::Missing, |v| Value::Integer(i64::from(v))),
        FieldValue::Character(Some(s)) | FieldValue::Memo(s) if !s.trim().is_empty() => Value::Text(s.trim().to_owned()),
        FieldValue::Date(Some(d)) => Value::Text(format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())),
        _ => Value::Missing,
    }
}

fn read_geoparquet(path: &Path) -> Result<Parts, Error> {
    let bad = |e: &dyn std::fmt::Display| Error::Input(format!("the GeoParquet file could not be read: {e}"));
    let builder = ParquetRecordBatchReaderBuilder::try_new(fs::File::open(path)?).map_err(|e| bad(&e))?;
    let geo = builder
        .metadata()
        .file_metadata()
        .key_value_metadata()
        .and_then(|all| all.iter().find(|kv| kv.key == "geo")?.value.clone());
    let Some(geo) = geo else { return input("this Parquet file has no GeoParquet metadata") };
    let geo: serde_json::Value = serde_json::from_str(&geo).map_err(|e| bad(&e))?;
    let primary = geo["primary_column"].as_str().unwrap_or("geometry").to_owned();
    let about = &geo["columns"][&primary];
    if about["encoding"].as_str() != Some("WKB") {
        return input(format!("the GeoParquet encoding {} is not supported; save the file with WKB geometry", about["encoding"]));
    }
    // A missing entry means longitude/latitude; an explicit null means unknown.
    let crs = match about.get("crs") {
        None => Some(Crs::from_epsg(4326)?),
        Some(json) => Crs::from_projjson(json),
    };
    let is_geometry = |name: &str| geo["columns"].get(name).is_some();
    let mut columns: Vec<Column> = builder
        .schema()
        .fields()
        .iter()
        .filter(|f| !is_geometry(f.name()) && (f.data_type().is_numeric() || can_cast_types(f.data_type(), &DataType::Utf8)))
        .filter(|f| !f.data_type().is_nested() && !is_binary(f.data_type()))
        .map(|f| Column { name: f.name().clone(), values: Vec::new() })
        .collect();
    let mut shapes = Vec::new();
    for batch in builder.build().map_err(|e| bad(&e))? {
        let batch: RecordBatch = batch.map_err(|e| bad(&e))?;
        let Some(raw) = batch.column_by_name(&primary) else {
            return input(format!("the geometry column {primary} is missing"));
        };
        let raw = cast(raw, &DataType::LargeBinary).map_err(|e| bad(&e))?;
        for wkb in raw.as_binary::<i64>() {
            let row = shapes.len() + 1;
            let Some(wkb) = wkb else { return input(format!("row {row} has no shape")) };
            shapes.push(from_wkb(wkb).map_err(|e| Error::Input(format!("row {row}: {e}")))?);
        }
        for column in &mut columns {
            let array = batch.column_by_name(&column.name).expect("a column of the schema");
            column.values.extend(arrow_values(array).map_err(|e| bad(&e))?);
        }
    }
    Ok((shapes, columns, crs))
}

fn is_binary(kind: &DataType) -> bool {
    matches!(kind, DataType::Binary | DataType::LargeBinary | DataType::BinaryView | DataType::FixedSizeBinary(_))
}

fn arrow_values(array: &dyn Array) -> Result<Vec<Value>, arrow_schema::ArrowError> {
    use DataType::*;
    Ok(match array.data_type() {
        Boolean | Int8 | Int16 | Int32 | Int64 | UInt8 | UInt16 | UInt32 => {
            let array = cast(array, &Int64)?;
            array.as_primitive::<Int64Type>().iter().map(|v| v.map_or(Value::Missing, Value::Integer)).collect()
        }
        kind if kind.is_floating() || kind.is_decimal() => {
            let array = cast(array, &Float64)?;
            let finite = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or(Value::Missing, Value::Number);
            array.as_primitive::<Float64Type>().iter().map(finite).collect()
        }
        _ => {
            let array = cast(array, &LargeUtf8)?;
            array.as_string::<i64>().iter().map(|v| v.map_or(Value::Missing, |s| Value::Text(s.to_owned()))).collect()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapefile::dbase::encoding::Encoding as _;

    #[test]
    fn encodings_are_found_under_their_usual_names() {
        for name in ["windows-1253", "Windows-1253", "1253", "CP1253", "ANSI 1253", "ISO-8859-7", "88597", "ISO 88597"] {
            let greek = find_encoding(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(greek.decode(b"\xcb\xc9\xc2").unwrap(), "\u{39b}\u{399}\u{392}", "{name}");
        }
        assert!(find_encoding("UTF-8").is_some() && find_encoding("65001").is_some());
        assert!(find_encoding("nonsense").is_none() && find_encoding("").is_none());
    }
}
