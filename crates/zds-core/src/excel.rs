//! Tables in Excel workbooks. Statistical offices put titles and notes above a
//! table, and headings in more than one row, so the table has to be found first.

use crate::error::{Error, input};
use calamine::{Data, Range, Reader, Sheets, open_workbook_auto};
use std::{collections::HashSet, fs::File, io::BufReader, path::Path};

/// A sheet of a workbook, and the size of what is in it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Sheet {
    pub name: String,
    pub rows: usize,
    pub columns: usize,
}

pub fn is_workbook(path: &Path) -> bool {
    let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    matches!(&ending[..], "xlsx" | "xlsm" | "xlsb" | "xls" | "ods")
}

fn bad(e: calamine::Error) -> Error {
    Error::Input(format!("the workbook could not be read: {e}"))
}

fn open(path: &Path) -> Result<Sheets<BufReader<File>>, Error> {
    open_workbook_auto(path).map_err(bad)
}

/// The sheets that hold something.
pub fn sheets(path: &Path) -> Result<Vec<Sheet>, Error> {
    let mut book = open(path)?;
    let mut found = Vec::new();
    for name in book.sheet_names() {
        let (rows, columns) = book.worksheet_range(&name).map_err(bad)?.get_size();
        if rows > 0 {
            found.push(Sheet { name, rows, columns });
        }
    }
    Ok(found)
}

/// The rows of a sheet from the headings of its table on, all equally long.
/// `label` puts headings that stand above several columns before the names of
/// those columns, where the names alone would not tell them apart.
pub(crate) fn rows(path: &Path, sheet: Option<&str>, label: bool) -> Result<Vec<Vec<String>>, Error> {
    let mut book = open(path)?;
    let names = book.sheet_names();
    let name = match sheet {
        Some(wanted) => match names.iter().find(|n| n.trim().eq_ignore_ascii_case(wanted.trim())) {
            Some(name) => name.clone(),
            None => return input(format!("the workbook has no sheet called {wanted}; its sheets are {}", names.join(", "))),
        },
        None => match &sheets(path)?[..] {
            [] => return input("the workbook is empty"),
            [only] => only.name.clone(),
            _ => return input(format!("the workbook has several sheets; choose one of {}", names.join(", "))),
        },
    };
    let range = book.worksheet_range(&name).map_err(bad)?;
    let mut rows = table(&range);
    if rows.is_empty() {
        return input(format!("the sheet {name} is empty"));
    }
    if label {
        let above = above(&range);
        name_columns(&mut rows[0], above);
    }
    Ok(rows)
}

fn filled(row: &[Data]) -> usize {
    row.iter().filter(|c| !text(c).is_empty()).count()
}

/// The first row that is more than half as full as the fullest one. Titles and
/// notes above a table fill one or two cells.
fn head(range: &Range<Data>) -> usize {
    let most = range.rows().map(filled).max().unwrap_or(0);
    range.rows().position(|row| 2 * filled(row) > most).unwrap_or(0)
}

fn table(range: &Range<Data>) -> Vec<Vec<String>> {
    range.rows().skip(head(range)).map(|row| row.iter().map(text).collect::<Vec<_>>()).filter(|row| row.iter().any(|c| !c.is_empty())).collect()
}

/// The row above the headings, if it holds more than a title.
fn above(range: &Range<Data>) -> Option<Vec<String>> {
    let row = range.rows().nth(head(range).checked_sub(1)?)?;
    (filled(row) > 1).then(|| row.iter().map(text).collect())
}

fn name_columns(names: &mut [String], above: Option<Vec<String>>) {
    let mut seen = HashSet::new();
    let repeated = names.iter().any(|n| !n.is_empty() && !seen.insert(n.to_lowercase()));
    if let (true, Some(above)) = (repeated, above) {
        // A heading over several columns is written in the first of them.
        let mut group = String::new();
        for (name, over) in names.iter_mut().zip(above) {
            if !over.is_empty() {
                group = over;
            }
            if !group.is_empty() {
                *name = format!("{group} {name}").trim().to_owned();
            }
        }
    }
    let mut seen = HashSet::new();
    for (i, name) in names.iter_mut().enumerate() {
        if name.is_empty() {
            *name = format!("Column {}", i + 1);
        }
        let plain = name.clone();
        let mut n = 2;
        while !seen.insert(name.to_lowercase()) {
            *name = format!("{plain} {n}");
            n += 1;
        }
    }
}

fn text(cell: &Data) -> String {
    match cell {
        Data::Empty | Data::Error(_) => String::new(),
        Data::Bool(v) => u8::from(*v).to_string(),
        Data::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        other => other.to_string().trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(rows: &[&[&str]]) -> Range<Data> {
        let cells = rows.iter().enumerate().flat_map(|(i, row)| {
            row.iter().enumerate().filter(|(_, c)| !c.is_empty()).map(move |(j, c)| {
                let value = c.parse().map_or_else(|_| Data::String((*c).into()), Data::Float);
                calamine::Cell::new((i as u32, j as u32), value)
            })
        });
        Range::from_sparse(cells.collect()).unwrap()
    }

    #[test]
    fn a_table_is_found_below_titles_and_group_headings() {
        let sheet = range(&[
            &["Table 1: moves"], &["A note"], &["", "", "", "All", "", "Males", ""],
            &["Code", "Name", "Age", "In", "Out", "In ", "Out"],
            &["E1", "One", "0-4", "3", "2.5", "1", "1"], &["E2", "Two", "5-9", "4", "2", "2", "1"],
        ]);
        let mut rows = table(&sheet);
        assert_eq!(rows.len(), 3);
        name_columns(&mut rows[0], above(&sheet));
        assert_eq!(rows[0], ["Code", "Name", "Age", "All In", "All Out", "Males In", "Males Out"]);
        assert_eq!(rows[1], ["E1", "One", "0-4", "3", "2.5", "1", "1"]);
    }

    #[test]
    fn a_title_above_two_columns_is_not_the_headings() {
        assert_eq!(table(&range(&[&["Population"], &["Code", "People"], &["1", "5"]]))[0], ["Code", "People"]);
    }

    #[test]
    fn repeated_and_empty_names_are_told_apart() {
        let mut names = ["A", "a", "", "B"].map(str::to_owned);
        name_columns(&mut names, None);
        assert_eq!(names, ["A", "a 2", "Column 3", "B"]);
    }
}
