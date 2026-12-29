//! GeoJSON maps and Excel workbooks, as statistical offices publish them.

use rust_xlsxwriter::Workbook;
use std::{fs, path::{Path, PathBuf}};
use tempfile::{TempDir, tempdir};
use zds_core::{Fields, Layer, Only, Project, ReadOptions, excel::sheets, flows::{FlowOptions, read_flows}, table::{Value, read_table}};

/// Three squares in a row. The middle one has a hole, and rings that run the
/// wrong way or are not closed are put right.
fn map(crs: &str, more: &str) -> String {
    format!(
        r#"{{"type":"FeatureCollection",{crs}"features":[
        {{"type":"Feature","id":7,"properties":{{"code":"A","people":10,"zeta":1.5,"alpha":null}},
          "geometry":{{"type":"Polygon","coordinates":[[[0,0,5],[0,10,5],[10,10,5],[10,0,5],[0,0,5]]]}}}},
        {{"type":"Feature","properties":{{"code":"B","people":20,"zeta":2,"extra":true}},
          "geometry":{{"type":"MultiPolygon","coordinates":[[[[10,0],[20,0],[20,10],[10,10]],[[14,4],[16,4],[16,6],[14,6],[14,4]]]]}}}},
        {{"type":"Feature","properties":{{"code":"C","people":30,"zeta":3}},
          "geometry":{{"type":"Polygon","coordinates":[[[20,0],[30,0],[30,10],[20,10],[20,0]]]}}}}]{more}}}"#
    )
}

fn save(dir: &TempDir, name: &str, text: &str) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

fn by_code() -> ReadOptions {
    ReadOptions { id_field: Some("code".into()), ..Default::default() }
}

const BRITISH: &str = r#""crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::27700"}},"#;

#[test]
fn a_geojson_map_becomes_a_project() {
    let dir = tempdir().unwrap();
    let layer = Layer::read(&save(&dir, "map.geojson", &map(BRITISH, "")), &by_code()).unwrap();
    assert_eq!(layer.ids, ["A", "B", "C"]);
    assert_eq!(layer.columns.iter().map(|c| &c.name[..]).collect::<Vec<_>>(), ["code", "people", "zeta", "alpha", "extra"]);
    assert_eq!(layer.columns[4].values, [Value::Missing, Value::Integer(1), Value::Missing]);
    assert_eq!(layer.crs.as_ref().unwrap().epsg, Some(27700));
    assert_eq!(layer.shapes[1][0].len(), 2, "the hole");
    assert!(layer.shapes.iter().flatten().flatten().all(|r| r.first() == r.last()));
    assert_eq!(zds_core::geometry::centroid(&layer.shapes[0]), ([5.0, 5.0], 100.0));
    assert_eq!(zds_core::geometry::centroid(&layer.shapes[1]).1, 96.0);

    let mut project = Project::create(&dir.path().join("p.gpkg"), &dir.path().join("map.geojson"), &by_code(), &Fields::All).unwrap();
    let kept = project.layer().unwrap();
    assert_eq!((kept.ids.clone(), &kept.shapes), (layer.ids, &layer.shapes));
    let (graph, _) = project.graph(&Default::default(), &kept).unwrap();
    assert_eq!(graph.edges().collect::<Vec<_>>(), [(0, 1, 10.0), (1, 2, 10.0)]);
}

#[test]
fn geojson_without_a_system_is_longitude_and_latitude() {
    let dir = tempdir().unwrap();
    let epsg = |crs: &str| Layer::read(&save(&dir, "m.json", &map(crs, "")), &by_code()).unwrap().crs.and_then(|c| c.epsg);
    assert_eq!(epsg(""), Some(4326));
    assert_eq!(epsg(r#""crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:OGC:1.3:CRS84"}},"#), Some(4326));
    assert_eq!(epsg(r#""crs":{"type":"name","properties":{"name":"EPSG:27700"}},"#), Some(27700));
    assert_eq!(epsg(r#""crs":{"type":"name","properties":{"name":"local grid"}},"#), None);
}

#[test]
fn geojson_that_cannot_be_used_says_why() {
    let dir = tempdir().unwrap();
    let error = |text: &str| Layer::read(&save(&dir, "m.geojson", text), &by_code()).unwrap_err().to_string();
    assert!(error(&map("", r#","exceededTransferLimit":true"#)).contains("only part"));
    assert!(error(&map(r#""properties":{"exceededTransferLimit":true},"#, "")).contains("only part"));
    assert!(error(&map("", "").replace("MultiPolygon", "MultiPoint")).contains("row 2 is not a polygon"));
    assert!(error(r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":null,"properties":{}}]}"#).contains("no shape"));
    assert!(error(r#"{"type":"Point","coordinates":[1,2]}"#).contains("FeatureCollection"));
    assert!(error("not JSON").contains("could not be read"));
}

/// As the Office for National Statistics lays out its moves between districts:
/// notes above, names over codes, origins as columns, dashes, and totals.
fn moves(dir: &Path) -> PathBuf {
    let mut book = Workbook::new();
    let notes = book.add_worksheet().set_name("Notes").unwrap();
    notes.write(0, 0, "About these data").unwrap();
    let sheet = book.add_worksheet().set_name("T2").unwrap();
    sheet.write(0, 0, "Table 2: moves").unwrap();
    let rows: [[&str; 6]; 6] = [
        ["DESTINATION", "ORIGIN---->", "One", "Two", "Three", "Total"],
        ["INLA", "OUTLA", "A", "B", "C", ""],
        ["One", "A", "-", "5", "7", "12"],
        ["Two", "B", "3", "-", "1", "4"],
        ["Three", "C", "2", "9", "-", "11"],
        ["Total", "", "5", "14", "8", "27"],
    ];
    for (i, row) in rows.iter().enumerate() {
        for (j, cell) in row.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            let at = (i as u32 + 2, j as u16);
            match cell.parse::<f64>() {
                Ok(number) => sheet.write(at.0, at.1, number).unwrap(),
                Err(_) => sheet.write(at.0, at.1, *cell).unwrap(),
            };
        }
    }
    let people = book.add_worksheet().set_name("People").unwrap();
    people.write(0, 0, "Population").unwrap();
    for (i, (code, count)) in [("Code", None), ("A", Some(100.0)), ("B", Some(200.5)), ("C", Some(300.0))].into_iter().enumerate() {
        people.write(i as u32 + 1, 0, code).unwrap();
        match count {
            Some(count) => people.write(i as u32 + 1, 1, count).unwrap(),
            None => people.write(i as u32 + 1, 1, "People").unwrap(),
        };
    }
    let path = dir.join("moves.xlsx");
    book.save(&path).unwrap();
    path
}

#[test]
fn flows_are_read_from_a_sheet_and_say_which_way_they_go() {
    let dir = tempdir().unwrap();
    let layer = Layer::read(&save(&dir, "map.geojson", &map(BRITISH, "")), &by_code()).unwrap();
    let book = moves(dir.path());
    assert!(read_flows(&book, &layer, &FlowOptions::default()).unwrap_err().to_string().contains("several sheets; choose one of Notes, T2, People"));

    let options = FlowOptions { sheet: Some("t2".into()), ..Default::default() };
    let (flows, report) = read_flows(&book, &layer, &options).unwrap();
    assert_eq!(report.corner.as_deref(), Some("DESTINATION | ORIGIN----> | INLA | OUTLA"));
    assert_eq!((report.between, report.total, report.outside.len()), (27.0, 27.0, 0), "totals are not counted");
    assert_eq!(flows[0], (0, 1, 5.0), "rows are taken as origins");

    let (flows, _) = read_flows(&book, &layer, &FlowOptions { swap: true, ..options }).unwrap();
    assert_eq!(flows, [(0, 1, 3.0), (0, 2, 2.0), (1, 0, 5.0), (1, 2, 9.0), (2, 0, 7.0), (2, 1, 1.0)]);
}

#[test]
fn fields_are_added_from_a_sheet() {
    let dir = tempdir().unwrap();
    let mut project = Project::create(&dir.path().join("p.gpkg"), &save(&dir, "map.geojson", &map(BRITISH, "")), &by_code(), &Fields::All).unwrap();
    let book = moves(dir.path());
    assert_eq!(sheets(&book).unwrap().iter().map(|s| (&s.name[..], s.rows, s.columns)).collect::<Vec<_>>(), [("Notes", 1, 1), ("T2", 8, 6), ("People", 5, 2)]);
    assert!(read_table(&book, Some("Nowhere")).unwrap_err().to_string().contains("no sheet called Nowhere"));
    let joined = project.add_sheet(&book, Some("People"), Some("Code"), None, &Fields::Named(vec!["People_".into()]));
    assert!(joined.unwrap_err().to_string().contains("the fields are Code, People"));
    let joined = project.add_sheet(&book, Some("People"), Some("Code"), None, &Fields::Named(vec!["People".into()]));
    // The map already has a field of that name, whatever its capitals.
    assert!(joined.unwrap_err().to_string().contains("already has a field"));
    let table = read_table(&book, Some("People")).unwrap();
    assert_eq!(table[1].values, [100.0, 200.5, 300.0].map(Value::Number));
}

#[test]
fn a_project_can_hold_part_of_a_map() {
    let dir = tempdir().unwrap();
    let file = save(&dir, "map.geojson", &map(BRITISH, ""));
    let only = |values: &[&str]| ReadOptions { only: Some(Only { field: "CODE".into(), values: values.iter().map(|v| v.to_string()).collect() }), ..by_code() };
    assert_eq!(Layer::read(&file, &only(&["b*", "C"])).unwrap().ids, ["B", "C"]);
    assert!(Layer::read(&file, &only(&["D"])).unwrap_err().to_string().contains("no unit is left where CODE is D"));

    let mut project = Project::create(&dir.path().join("p.gpkg"), &file, &only(&["b", "c"]), &Fields::Named(vec!["people".into()])).unwrap();
    // The same file lines up by itself, also when it holds more.
    let joined = project.add_fields(&file, None, None, &Fields::Named(vec!["zeta".into()])).unwrap();
    assert_eq!((joined.unmatched_units, joined.unmatched_rows), (0, 0));
    let layer = project.layer().unwrap();
    assert_eq!((layer.numbers("people").unwrap(), layer.numbers("zeta").unwrap()), (vec![20.0, 30.0], vec![2.0, 3.0]));
    assert_eq!(project.map_only().unwrap().unwrap().to_string(), "CODE is b or c");
}
