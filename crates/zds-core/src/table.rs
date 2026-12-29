//! Attribute values, and tables that are joined to a map.

use crate::{error::{Error, input}, excel};
use std::{collections::HashMap, path::Path};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Missing,
    Integer(i64),
    Number(f64),
    Text(String),
}

impl Value {
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Integer(v) => Some(*v as f64),
            Value::Number(v) => Some(*v),
            Value::Text(s) => s.trim().parse().ok(),
            Value::Missing => None,
        }
        .filter(|v| v.is_finite())
    }

    /// The value as an identifier; `None` when missing or blank.
    pub fn text(&self) -> Option<String> {
        match self {
            Value::Integer(v) => Some(v.to_string()),
            Value::Number(v) => Some(v.to_string()),
            Value::Text(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
            Value::Missing => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub values: Vec<Value>,
}

/// Finds a column by name, ignoring case.
pub fn column<'a>(columns: &'a [Column], name: &str) -> Result<&'a Column, Error> {
    columns.iter().find(|c| c.name.to_lowercase() == name.to_lowercase()).ok_or_else(|| {
        let names: Vec<_> = columns.iter().map(|c| c.name.as_str()).collect();
        Error::Input(format!("there is no field called {name}; the fields are {}", names.join(", ")))
    })
}

/// Reads a table from a CSV file, or from a sheet of an Excel workbook. The sheet
/// may be left out if there is only one.
pub fn read_table(path: &Path, sheet: Option<&str>) -> Result<Vec<Column>, Error> {
    if !excel::is_workbook(path) {
        return read_csv(path);
    }
    let mut rows = excel::rows(path, sheet, true)?.into_iter();
    let names = rows.next().unwrap_or_default();
    let mut cells = vec![Vec::new(); names.len()];
    for row in rows {
        for (column, cell) in cells.iter_mut().zip(row) {
            column.push(cell);
        }
    }
    Ok(names.into_iter().zip(cells).map(|(name, cells)| Column { name, values: typed(cells) }).collect())
}

/// Reads a CSV with a header row, separated by commas, semicolons or tabs.
/// A column is numeric only if every value is, and codes with leading zeros
/// stay as text.
pub fn read_csv(path: &Path) -> Result<Vec<Column>, Error> {
    let bytes = std::fs::read(path)?;
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return input("the CSV is not UTF-8 text; save it again as \"CSV UTF-8\"");
    };
    let text = text.trim_start_matches('\u{feff}');
    let mut reader = csv::ReaderBuilder::new().delimiter(delimiter(text)).trim(csv::Trim::All).from_reader(text.as_bytes());
    let names: Vec<String> = reader.headers().map_err(bad)?.iter().map(str::to_owned).collect();
    let mut cells = vec![Vec::new(); names.len()];
    for row in reader.records() {
        for (column, cell) in cells.iter_mut().zip(row.map_err(bad)?.iter()) {
            column.push(cell.to_owned());
        }
    }
    Ok(names.into_iter().zip(cells).map(|(name, cells)| Column { name, values: typed(cells) }).collect())
}

/// All rows of a CSV or sheet as they are, the header included. Letters that are
/// not UTF-8 are replaced, which only spoils names.
pub(crate) fn read_rows(path: &Path, sheet: Option<&str>) -> Result<Vec<csv::StringRecord>, Error> {
    if excel::is_workbook(path) {
        return Ok(excel::rows(path, sheet, false)?.into_iter().map(Into::into).collect());
    }
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    let mut reader = csv::ReaderBuilder::new().has_headers(false).delimiter(delimiter(text)).trim(csv::Trim::All).from_reader(text.as_bytes());
    reader.records().collect::<Result<_, _>>().map_err(bad)
}

fn bad(e: csv::Error) -> Error {
    Error::Input(format!("the CSV could not be read: {e}"))
}

/// The separator that the first line has most of.
fn delimiter(text: &str) -> u8 {
    let header = text.lines().next().unwrap_or_default();
    let count = |d: u8| header.bytes().filter(|&b| b == d).count();
    [b'\t', b';', b','].into_iter().max_by_key(|&d| count(d)).expect("three candidates")
}

fn typed(cells: Vec<String>) -> Vec<Value> {
    let convert = |parse: &dyn Fn(&str) -> Option<Value>| -> Option<Vec<Value>> {
        cells.iter().map(|c| if c.is_empty() { Some(Value::Missing) } else { parse(c) }).collect()
    };
    let is_code = |c: &str| {
        let digits = c.trim_start_matches('-');
        c.starts_with('+') || (digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0."))
    };
    convert(&|c| if is_code(c) { None } else { c.parse().ok().map(Value::Integer) })
        .or_else(|| {
            convert(&|c| {
                // Rules out words such as "inf" and "nan", which also parse.
                let numeric = !is_code(c) && c.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.');
                c.parse().ok().filter(|v: &f64| numeric && v.is_finite()).map(Value::Number)
            })
        })
        .unwrap_or_else(|| cells.into_iter().map(|c| if c.is_empty() { Value::Missing } else { Value::Text(c) }).collect())
}

pub struct Joined {
    /// The table's columns, reordered to match the units.
    pub columns: Vec<Column>,
    /// Units with no row in the table; their values are missing.
    pub unmatched_units: usize,
    /// Rows whose key matches no unit.
    pub unmatched_rows: usize,
}

/// Lines up the chosen `fields` with units by comparing `key` to unit ids.
pub fn join(table: &[Column], key: &str, fields: &[String], ids: &[String]) -> Result<Joined, Error> {
    let mut rows = HashMap::new();
    for (row, value) in column(table, key)?.values.iter().enumerate() {
        if let Some(code) = value.text()
            && rows.insert(code.clone(), row).is_some()
        {
            return input(format!("{key} {code} appears more than once in the table"));
        }
    }
    let matches: Vec<Option<usize>> = ids.iter().map(|id| rows.get(id).copied()).collect();
    let found = matches.iter().flatten().count();
    if found == 0 {
        return input(format!("no value of {key} matches a unit on the map"));
    }
    let columns = fields
        .iter()
        .map(|name| {
            let source = column(table, name)?;
            let pick = |m: &Option<usize>| m.map_or(Value::Missing, |row| source.values[row].clone());
            Ok(Column { name: source.name.clone(), values: matches.iter().map(pick).collect() })
        })
        .collect::<Result<_, Error>>()?;
    Ok(Joined { columns, unmatched_units: ids.len() - found, unmatched_rows: rows.len() - found })
}
