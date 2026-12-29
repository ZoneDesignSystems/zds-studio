use std::{fs, path::PathBuf};
use tempfile::TempDir;
use zds_core::{
    Aim, Content, ContiguitySpec, Criterion, Fields, Layer, Project, ReadOptions, Spec, dissolve,
    geometry::Shape,
    table::{Value, column},
};

fn square(x: f64, y: f64, side: f64) -> Shape {
    vec![vec![vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side], [x, y]]]]
}

fn area(shape: &Shape) -> f64 {
    // Measured from a corner, because large coordinates lose digits.
    let ring = |r: &Vec<[f64; 2]>| {
        let [x, y] = r[0];
        r.windows(2).map(|w| (w[0][0] - x) * (w[1][1] - y) - (w[1][0] - x) * (w[0][1] - y)).sum::<f64>() / 2.0
    };
    shape.iter().flatten().map(ring).sum()
}

#[test]
fn merging_removes_inner_borders_and_keeps_corners() {
    // Odd coordinates that no grid holds exactly.
    let (o, s) = (100_000.1, 0.3);
    let cells: Vec<Shape> = (0..9).map(|i| square(o + s * f64::from(i % 3), o + s * f64::from(i / 3), s)).collect();
    // A ring of eight around the middle, and the middle.
    let zones = dissolve(&cells, &[0, 0, 0, 0, 1, 0, 0, 0, 0], 2);
    assert_eq!((zones[0].len(), zones[0][0].len()), (1, 2), "one polygon with one hole");
    assert_eq!((zones[1].len(), zones[1][0].len()), (1, 1));
    assert!((area(&zones[0]) - 8.0 * s * s).abs() < 1e-6 && (area(&zones[1]) - s * s).abs() < 1e-6);
    let corners: Vec<_> = cells.iter().flatten().flatten().flatten().collect();
    assert!(zones.iter().flatten().flatten().flatten().all(|p| corners.contains(&p)), "corners are exact");
    let hole: Vec<_> = zones[0][0][1].iter().rev().collect();
    assert!(zones[1][0][0].iter().all(|p| hole.contains(&p)), "both sides of a border agree");
}

#[test]
fn pieces_that_do_not_touch_stay_apart_and_different_corners_still_merge() {
    // One big square beside two small ones: the shared border has different corners.
    let shapes = [square(0.0, 0.0, 2.0), square(2.0, 0.0, 1.0), square(2.0, 1.0, 1.0), square(9.0, 9.0, 1.0)];
    let merged = &dissolve(&shapes, &[0; 4], 1)[0];
    assert_eq!(merged.len(), 2);
    assert!((area(merged) - 7.0).abs() < 1e-6);
}

fn project(dir: &TempDir) -> (Project, PathBuf) {
    let map = dir.path().join("map.shp");
    let table = shapefile::dbase::TableWriterBuilder::new()
        .add_character_field("code".try_into().unwrap(), 9)
        .add_numeric_field("people".try_into().unwrap(), 9, 0);
    let mut writer = shapefile::Writer::from_path(&map, table).unwrap();
    for i in 0..36 {
        let (x, y) = (f64::from(i % 6), f64::from(i / 6));
        let points = [[0., 0.], [0., 1.], [1., 1.], [1., 0.], [0., 0.]].map(|[a, b]| shapefile::Point::new(x + a, y + b));
        let mut record = shapefile::dbase::Record::default();
        record.insert("code".into(), shapefile::dbase::FieldValue::Character(Some(format!("0{i},a"))));
        record.insert("people".into(), shapefile::dbase::FieldValue::Numeric(Some(f64::from(50 + i))));
        writer.write_shape_and_record(&shapefile::Polygon::new(shapefile::PolygonRing::Outer(points.to_vec())), &record).unwrap();
    }
    drop(writer);
    fs::write(map.with_extension("prj"), zds_core::Crs::from_epsg(27700).unwrap().wkt).unwrap();
    let options = ReadOptions { id_field: Some("code".into()), ..Default::default() };
    let mut project = Project::create(&dir.path().join("p.gpkg"), &map, &options, &Fields::All).unwrap();
    let spec = Spec {
        criteria: vec![Criterion { aim: Aim::EqualTotals { field: "people".into(), squared: true }, weight: 1.0 }],
        zones: 4,
        compactness: 0.1,
        runs: 3,
        seed: 1,
        max_sweeps: 100,
        contiguity: ContiguitySpec::default(),
        graphics_card: None,
        annealing: true,
        exact_groups: false,
        fewest: 3,
        balance: true,
    };
    project.save_scenario("s", &spec).unwrap();
    project.run("s").unwrap();
    (project, map)
}

#[test]
fn every_format_holds_the_same_results() {
    let dir = TempDir::new().unwrap();
    let (project, _) = project(&dir);
    let zoning = project.zoning(1, 2).unwrap();
    for name in ["a.shp", "a.parquet"] {
        let path = dir.path().join(name);
        project.export(1, 2, Content::Areas, &path).unwrap();
        project.export(1, 2, Content::Areas, &path).unwrap(); // replaces its own files
        let read = Layer::read(&path, &ReadOptions { id_field: Some("AreaID".into()), ..Default::default() }).unwrap();
        let zones = read.numbers("ZoneID").unwrap();
        assert!(read.ids.iter().zip(&zones).zip(&zoning).all(|((id, z), w)| *id == w.0 && *z == f64::from(w.1)), "{name}");
        assert_eq!(read.shapes, project.layer().unwrap().shapes, "{name}");
        assert_eq!(read.crs.unwrap().epsg, Some(27700), "{name}");

        project.export(1, 2, Content::Zones, &path).unwrap();
        let read = Layer::read(&path, &ReadOptions::default()).unwrap();
        assert_eq!(read.len(), 4);
        assert_eq!(read.numbers("people").unwrap().iter().sum::<f64>(), f64::from((50..86).sum::<i32>()));
        assert_eq!(read.numbers("Areas").unwrap().iter().sum::<f64>(), 36.0);
        assert!((read.shapes.iter().map(area).sum::<f64>() - 36.0).abs() < 1e-6);
    }
    let csv = dir.path().join("a.csv");
    project.export(1, 1, Content::Areas, &csv).unwrap();
    let text = fs::read_to_string(&csv).unwrap();
    let first = project.zoning(1, 1).unwrap()[0].1;
    assert!(text.starts_with(&format!("AreaID,ZoneID\n\"00,a\",{first}\n")), "{text}");

    let gpkg = dir.path().join("a.gpkg");
    project.export(1, 1, Content::Zones, &gpkg).unwrap();
    let db = rusqlite::Connection::open(&gpkg).unwrap();
    let found: (i64, i64, i64) = db
        .query_row("SELECT count(*), sum(people), (SELECT srs_id FROM gpkg_contents) FROM zones", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    assert_eq!(found, (4, (50..86).sum(), 27700));
    assert!(Project::open(&gpkg).is_err());
    assert!(fs::read_dir(dir.path()).unwrap().all(|f| !f.unwrap().file_name().to_string_lossy().starts_with(".zds")));
}

#[test]
fn projects_and_source_maps_are_never_replaced() {
    let dir = TempDir::new().unwrap();
    let (project, map) = project(&dir);
    let before = fs::read(&map).unwrap();
    assert!(project.export(1, 1, Content::Areas, &map).unwrap_err().to_string().contains("came from"));
    assert!(project.export(1, 1, Content::Areas, project.path()).unwrap_err().to_string().contains("project"));
    assert!(project.export(1, 1, Content::Areas, &dir.path().join("a.txt")).is_err());
    assert!(project.export(9, 1, Content::Zones, &dir.path().join("a.shp")).is_err());
    assert_eq!(fs::read(&map).unwrap(), before);
    let layer = project.layer().unwrap();
    assert!(matches!(column(&layer.columns, "people").unwrap().values[0], Value::Number(_) | Value::Integer(_)));
}
