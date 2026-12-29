//! Looking at data files before they go into a project.

use crate::{Answer, Workshop, input, short};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::HashSet, path::Path};
use zds_core::{Control, Crs, Error, Layer, ReadOptions, excel, layer::is_map, table::{Column, Value as Cell, column, read_table}};

/// Fields described one by one. More would fill the memory of a small model.
const MOST_FIELDS: usize = 50;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DescribeFile {
    /// Full path of the file, or its name in the folder of ZDS Studio.
    file: String,
    /// Sheet of an Excel workbook.
    sheet: Option<String>,
    /// Text encoding of an old shapefile whose text cannot be read, such as windows-1253.
    encoding: Option<String>,
}

pub(crate) fn describe_file(workshop: &Workshop, a: DescribeFile, _: &Control) -> Answer {
    let path = workshop.file(&a.file)?;
    if is_map(&path) {
        let layer = Layer::read(&path, &ReadOptions { encoding: a.encoding, ..Default::default() })?;
        let mut found = json!({ "kind": "map", "areas": layer.len(), "coordinates": system(layer.crs.as_ref()) });
        add_fields(&mut found, &layer.columns);
        return Ok(found);
    }
    if excel::is_workbook(&path) && a.sheet.is_none() {
        let sheets = excel::sheets(&path)?;
        if sheets.len() > 1 {
            return Ok(json!({ "kind": "workbook", "sheets": sheets, "next": "call describe_file again with one sheet; a sheet of contents or notes says what the others hold" }));
        }
    }
    let table = read_table(&path, a.sheet.as_deref())?;
    let rows = table.first().map_or(0, |c| c.values.len());
    let first: Vec<Value> = (0..rows.min(4))
        .map(|row| table.iter().take(12).map(|c| cell(&c.values[row])).collect())
        .collect();
    let mut found = json!({ "kind": "table", "rows": rows, "first_rows": first });
    add_fields(&mut found, &table);
    Ok(found)
}

pub(crate) fn system(crs: Option<&Crs>) -> String {
    crs.map_or_else(|| "unknown; give it when making the project, such as EPSG:27700".into(), Crs::label)
}

/// Text from a file, cut to a length that no hidden message needs.
pub(crate) fn clip(text: &str) -> String {
    const MOST: usize = 120;
    if text.chars().count() > MOST { text.chars().take(MOST).chain(['…']).collect() } else { text.to_owned() }
}

fn cell(value: &Cell) -> Value {
    match value {
        Cell::Missing => Value::Null,
        Cell::Integer(v) => (*v).into(),
        Cell::Number(v) => short(*v),
        Cell::Text(s) => clip(s).into(),
    }
}

pub(crate) fn add_fields(found: &mut Value, columns: &[Column]) {
    found["fields"] = columns.iter().take(MOST_FIELDS).map(field).collect();
    if columns.len() > MOST_FIELDS {
        found["more_fields"] = columns[MOST_FIELDS..].iter().take(200).map(|c| clip(&c.name)).collect();
    }
}

fn field(column: &Column) -> Value {
    let values = &column.values;
    let missing = values.iter().filter(|v| v.text().is_none()).count();
    let numbers: Vec<f64> = values.iter().filter_map(Cell::number).collect();
    let mut found = Map::from_iter([("name".to_owned(), Value::from(clip(&column.name)))]);
    if missing > 0 {
        found.insert("missing".into(), missing.into());
    }
    if !numbers.is_empty() && numbers.len() + missing == values.len() {
        let (least, most) = numbers.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
        found.insert("least".into(), short(least));
        found.insert("most".into(), short(most));
        found.insert("total".into(), short(numbers.iter().sum()));
        return found.into();
    }
    let mut seen = HashSet::new();
    let texts: Vec<String> = values.iter().filter_map(Cell::text).collect();
    let different: Vec<&String> = texts.iter().filter(|t| seen.insert(t.as_str())).collect();
    if !numbers.is_empty() {
        found.insert("not_numbers".into(), (texts.len() - numbers.len()).into());
    }
    // A short list, such as regions, is given in full, so that nobody has to guess it.
    let short_list = different.len() <= 15 && different.len() < texts.len();
    let shown: Vec<String> = different.iter().take(if short_list { 15 } else { 3 }).map(|t| clip(t)).collect();
    found.insert(if short_list { "all_values" } else { "examples" }.into(), shown.into());
    if missing == 0 && different.len() == texts.len() {
        found.insert("different_in_every_row".into(), true.into());
    }
    found.into()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckMatch {
    /// The map, or the first of two files.
    file: String,
    /// Its field with the codes of the areas.
    field: String,
    /// Sheet of an Excel workbook.
    sheet: Option<String>,
    /// The table, or the second file.
    other_file: String,
    /// Its field with the codes of the areas.
    other_field: String,
    /// Sheet of an Excel workbook.
    other_sheet: Option<String>,
}

pub(crate) fn columns(path: &Path, sheet: Option<&str>) -> Result<Vec<Column>, Error> {
    if is_map(path) { Ok(Layer::read(path, &ReadOptions::default())?.columns) } else { read_table(path, sheet) }
}

pub(crate) fn check_match(workshop: &Workshop, a: CheckMatch, _: &Control) -> Answer {
    let codes = |file: &str, field: &str, sheet: Option<&str>| -> Result<(usize, Vec<String>), Error> {
        let table = columns(&workshop.file(file)?, sheet)?;
        let all: Vec<String> = column(&table, field)?.values.iter().filter_map(Cell::text).collect();
        let mut seen = HashSet::new();
        let different: Vec<String> = all.iter().filter(|c| seen.insert(c.as_str())).cloned().collect();
        Ok((all.len(), different))
    };
    let (rows, one) = codes(&a.file, &a.field, a.sheet.as_deref())?;
    let (other_rows, two) = codes(&a.other_file, &a.other_field, a.other_sheet.as_deref())?;
    if one.is_empty() || two.is_empty() {
        return input("one of these fields has no codes at all");
    }
    let only = |from: &[String], than: &[String]| -> Vec<String> {
        let than: HashSet<&String> = than.iter().collect();
        from.iter().filter(|c| !than.contains(c)).cloned().collect()
    };
    let (first, second) = (only(&one, &two), only(&two, &one));
    let show = |codes: &[String]| -> Value { json!({ "count": codes.len(), "examples": codes.iter().take(12).map(|c| clip(c)).collect::<Vec<_>>() }) };
    let verdict = match (first.is_empty(), second.is_empty()) {
        (true, true) => "every code matches",
        (true, false) => "every code of the first file is in the second, which has more; those extra rows will be left out",
        _ if first.len() == one.len() => "no code matches; these may be the wrong fields",
        _ => "some codes of the first file are missing in the second, so those areas would have no value; look for files of the same year",
    };
    let mut found = json!({ "in_both": one.len() - first.len(), "only_in_first": show(&first), "only_in_second": show(&second), "verdict": verdict });
    if rows > one.len() || other_rows > two.len() {
        found["repeated"] = json!({ "first": rows - one.len(), "second": other_rows - two.len(), "note": "a table that is added to a map needs one row for each area" });
    }
    Ok(found)
}
