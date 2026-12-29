use arrow_array::{ArrayRef, BinaryArray, Int64Array, RecordBatch, StringArray};
use parquet::{arrow::ArrowWriter, file::metadata::KeyValue};
use std::{fs, path::PathBuf, sync::Arc};
use tempfile::TempDir;
use zds_core::{
    Aim, ContiguitySpec, Control, Criterion, Crs, Fields, Layer, Measure, Project, Question, Range, ReadOptions, SourceState, Spec, Variable,
    geometry::{assemble, from_gpkg, from_wkb, inner_point, to_gpkg, to_wkb},
    flows::FlowOptions,
    migration::{Places, Wanted},
    spec::LinkEdits,
    table::{Value, read_csv},
};

const SIDE: i64 = 6;

/// A GeoParquet grid with codes A00.. and a population.
fn map(dir: &TempDir) -> PathBuf {
    grid_map(dir, (0..SIDE * SIDE).collect())
}

fn grid_map(dir: &TempDir, cells: Vec<i64>) -> PathBuf {
    let path = dir.path().join("map.parquet");
    let shapes: Vec<_> = cells
        .iter()
        .map(|&i| {
            let (x, y) = ((i % SIDE) as f64, (i / SIDE) as f64);
            to_wkb(&vec![vec![vec![[x, y], [x + 1.0, y], [x + 1.0, y + 1.0], [x, y + 1.0], [x, y]]]])
        })
        .collect();
    let batch = RecordBatch::try_from_iter([
        ("code", Arc::new(StringArray::from_iter_values(cells.iter().map(|i| format!("A{i:02}")))) as ArrayRef),
        ("fid", Arc::new(Int64Array::from_iter_values(cells.iter().map(|i| i * 7)))),
        ("pop", Arc::new(Int64Array::from_iter_values(cells.iter().map(|i| 50 + i * i % 17)))),
        ("geometry", Arc::new(BinaryArray::from_iter_values(&shapes))),
    ])
    .unwrap();
    let geo = r#"{"version":"1.1.0","primary_column":"geometry","columns":{"geometry":{"encoding":"WKB","geometry_types":["MultiPolygon"],"crs":{"id":{"authority":"EPSG","code":27700}}}}}"#;
    let mut writer = ArrowWriter::try_new(fs::File::create(&path).unwrap(), batch.schema(), None).unwrap();
    writer.append_key_value_metadata(KeyValue::new("geo".into(), geo.to_owned()));
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    path
}

fn options() -> ReadOptions {
    ReadOptions { id_field: Some("code".into()), ..Default::default() }
}

fn create(dir: &TempDir) -> Project {
    Project::create(&dir.path().join("p.gpkg"), &map(dir), &options(), &Fields::Named(vec!["POP".into()])).unwrap()
}

fn spec(size: &str) -> Spec {
    Spec {
        criteria: vec![Criterion { aim: Aim::EqualTotals { field: size.into(), squared: false }, weight: 1.0 }],
        zones: 4,
        compactness: 0.1,
        runs: 5,
        seed: 3,
        max_sweeps: 1000,
        contiguity: ContiguitySpec::default(),
        graphics_card: None,
        annealing: true,
        exact_groups: false,
        fewest: 3,
        balance: true,
    }
}

fn csv(dir: &TempDir, text: &str) -> PathBuf {
    let path = dir.path().join("table.csv");
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_project_gives_back_what_was_imported() {
    let dir = TempDir::new().unwrap();
    let original = Layer::read(&map(&dir), &options()).unwrap();
    let path = create(&dir).path().to_owned();
    let project = Project::open(&path).unwrap();
    let stored = project.layer().unwrap();
    assert_eq!(stored.ids, original.ids);
    assert_eq!(stored.shapes, original.shapes);
    assert_eq!(stored.crs, Some(Crs::from_epsg(27700).unwrap()));
    // Only the chosen column was copied.
    assert_eq!(project.field_names().unwrap(), ["pop"]);
    assert_eq!(stored.numbers("pop").unwrap(), original.numbers("pop").unwrap());
}

#[test]
fn runs_are_kept_and_can_be_repeated_after_reopening() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    project.save_scenario("equal", &spec("pop")).unwrap();
    let first = project.run("equal").unwrap();
    let path = project.path().to_owned();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let second = project.run("equal").unwrap();
    for rank in 1..=5 {
        assert_eq!(project.zoning(first, rank).unwrap(), project.zoning(second, rank).unwrap());
    }
    assert!(project.zoning(first, 6).is_err());

    // Editing the scenario leaves the record of earlier runs alone.
    project.save_scenario("equal", &Spec { zones: 3, ..spec("pop") }).unwrap();
    let runs = project.runs().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].spec, spec("pop"));
    assert!(runs[0].best_score <= runs[0].worst_score);
    assert_eq!(project.scenarios().unwrap()[0].1.zones, 3);
}

#[test]
fn a_failed_run_stores_nothing() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    project.save_scenario("bad", &Spec { zones: 1000, ..spec("pop") }).unwrap();
    assert!(project.run("bad").is_err());
    project.save_scenario("bad", &spec("missing")).unwrap();
    assert!(project.run("bad").is_err());
    assert!(project.runs().unwrap().is_empty());
}

#[test]
fn csv_columns_join_by_code_and_never_replace_data() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    // Rows are out of order, one code is unknown, and A00 has no row.
    let rows: String = (1..SIDE * SIDE).rev().map(|i| format!("A{i:02},{},x\n", i * 2)).collect();
    let table = csv(&dir, &format!("\u{feff}Area,Cases,Note\n{rows}Z99,1,x\n"));
    let joined = project.add_fields(&table, Some("area"), None, &Fields::Named(vec!["cases".into()])).unwrap();
    assert_eq!((joined.unmatched_units, joined.unmatched_rows), (1, 1));
    let layer = project.layer().unwrap();
    let cases = &layer.columns.iter().find(|c| c.name == "Cases").unwrap().values;
    assert_eq!((&cases[0], &cases[1], &cases[35]), (&Value::Missing, &Value::Integer(2), &Value::Integer(70)));
    // A missing value is reported, not treated as zero.
    assert!(layer.numbers("Cases").unwrap_err().to_string().contains("A00"));
    assert!(project.add_fields(&table, Some("Area"), None, &Fields::Named(vec!["CASES".into()])).is_err());
    assert_eq!(project.field_names().unwrap(), ["pop", "Cases"]);
}

#[test]
fn fields_can_be_removed_unless_something_needs_them() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    let rows = |head: &str| (0..SIDE * SIDE).fold(head.to_owned(), |t, i| format!("{t}\nA{i:02},{i},{}", 2 * i));
    let table = csv(&dir, &rows("code,wrong,\"odd \"\"name\""));
    project.add_fields(&table, Some("code"), None, &Fields::All).unwrap();
    project.save_scenario("pop", &spec("pop")).unwrap();
    let run = project.run("pop").unwrap();
    let zones = project.zoning(run, 1).unwrap();
    let before = project.layer().unwrap();
    assert_eq!((project.sources().unwrap().len(), project.field_uses().unwrap()), (2, vec![("pop".to_owned(), format!("run {run}"))]));

    // All or none.
    let all = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let needed = project.remove_fields(&all(&["wrong", "POP"])).unwrap_err().to_string();
    assert!(needed.contains(&format!("run {run}")), "{needed}");
    assert!(project.remove_fields(&all(&["wrong", "nothing"])).is_err());
    assert_eq!(project.field_names().unwrap().len(), 3);

    project.remove_fields(&all(&["WRONG", "odd \"name"])).unwrap();
    assert_eq!(project.field_names().unwrap(), ["pop"]);
    // The table is no source any more, and the map still is.
    assert_eq!(project.sources().unwrap().len(), 1);
    drop(project);
    let mut project = Project::open(&dir.path().join("p.gpkg")).unwrap();
    let after = project.layer().unwrap();
    assert_eq!((&after.ids, &after.shapes, &after.columns[0].values), (&before.ids, &before.shapes, &before.columns[0].values));
    assert_eq!(project.zoning(run, 1).unwrap(), zones);
    let db = rusqlite::Connection::open(dir.path().join("p.gpkg")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'areas'"), 6);
    assert_eq!((count("SELECT count(*) FROM rtree_areas_geom"), count(&format!("SELECT count(*) FROM zones_run_{run}"))), (36, 36));
    assert_eq!(db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
    drop(db);
    // The names are free again.
    project.add_fields(&table, Some("code"), None, &Fields::Named(vec!["wrong".into()])).unwrap();
}

#[test]
fn unusable_csv_tables_are_refused() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    for text in ["code,v\nA01,1\nA01,2\n", "code,v\nnone,1\n", "other,v\nA01,1\n"] {
        assert!(project.add_fields(&csv(&dir, text), Some("code"), None, &Fields::All).is_err(), "{text}");
    }
    assert_eq!(project.sources().unwrap().len(), 1);
}

#[test]
fn csv_types_are_cautious() {
    let dir = TempDir::new().unwrap();
    let read = |text: &str| {
        let table = read_csv(&csv(&dir, text)).unwrap();
        table.into_iter().map(|c| c.values).collect::<Vec<_>>()
    };
    let text = |s: &str| Value::Text(s.into());
    let columns = read("code;whole;real;mixed;word\n007;1;0.5;1;nan\n010;;-2;a;inf\n");
    assert_eq!(columns[0], [text("007"), text("010")]);
    assert_eq!(columns[1], [Value::Integer(1), Value::Missing]);
    assert_eq!(columns[2], [Value::Number(0.5), Value::Number(-2.0)]);
    assert_eq!(columns[3], [text("1"), text("a")]);
    assert_eq!(columns[4], [text("nan"), text("inf")]);
}

#[test]
fn existing_files_are_never_replaced_and_failures_leave_nothing() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("p.gpkg");
    fs::write(&path, "precious").unwrap();
    assert!(Project::create(&path, &map(&dir), &options(), &Fields::All).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"precious");
    assert!(Project::open(&path).is_err());
    let other = dir.path().join("q.gpkg");
    assert!(Project::create(&other, &map(&dir), &options(), &Fields::Named(vec!["nope".into()])).is_err());
    assert!(!other.exists());
}

#[test]
fn fields_that_clash_with_project_names_are_renamed() {
    let dir = TempDir::new().unwrap();
    let project = Project::create(&dir.path().join("p.gpkg"), &map(&dir), &options(), &Fields::All).unwrap();
    assert_eq!(project.field_names().unwrap(), ["code", "fid_source", "pop"]);
    assert_eq!(project.layer().unwrap().numbers("fid_source").unwrap()[2], 14.0);
}

#[test]
fn changes_to_the_original_are_noticed() {
    let dir = TempDir::new().unwrap();
    let project = create(&dir);
    let state = || project.sources().unwrap()[0].state.clone();
    assert_eq!(state(), SourceState::Unchanged);
    fs::write(dir.path().join("map.parquet"), "edited").unwrap();
    assert_eq!(state(), SourceState::Changed);
    fs::remove_file(dir.path().join("map.parquet")).unwrap();
    assert_eq!(state(), SourceState::Missing);
}

#[test]
fn shapes_survive_encoding() {
    let square = |x: f64, y: f64, s: f64| vec![[x, y], [x, y + s], [x + s, y + s], [x + s, y], [x, y]];
    // An outer ring with a hole, an island in that hole, and a separate part.
    let shape = assemble(vec![square(0.0, 0.0, 10.0), square(4.0, 4.0, 1.0), square(20.0, 0.0, 2.0)], vec![square(3.0, 3.0, 4.0)]);
    assert_eq!(shape.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1, 1]);
    assert_eq!(from_wkb(&to_wkb(&shape)).unwrap(), shape);
    let blob = to_gpkg(&shape, 27700);
    assert_eq!(from_gpkg(&blob).unwrap(), shape);
    for end in 0..blob.len() {
        assert!(from_gpkg(&blob[..end]).is_err());
    }
}

#[test]
fn coordinate_systems_are_recognised() {
    // Full official names, as the UK map of the IMAGE Studio has them, but only if one system has the name.
    let named = |name: &str| Crs::from_wkt(&format!(r#"PROJCS["{name}",GEOGCS["OSGB 1936",UNIT["degree",0.0174532925199433]],UNIT["m",1.0]]"#)).epsg;
    assert_eq!(named("OSGB 1936 / British National Grid"), Some(27700));
    assert_eq!(named("My own grid"), None);
    let code = |wkt: &str| Crs::from_wkt(wkt).epsg;
    assert_eq!(code(r#"PROJCS["British_National_Grid",GEOGCS["GCS_OSGB_1936"]]"#), Some(27700));
    assert_eq!(code(r#"PROJCS["WGS_1984_UTM_Zone_34N",GEOGCS["x"]]"#), Some(32634));
    assert_eq!(code(&Crs::from_epsg(2100).unwrap().wkt), Some(2100));
    // Only the base system has a code here, so the whole must stay unknown.
    assert_eq!(code(r#"PROJCS["Local",GEOGCS["WGS 84",AUTHORITY["EPSG","4326"]],UNIT["m",1]]"#), None);
    assert!(Crs::parse("nonsense").is_err());
}

#[test]
fn fields_can_be_added_later_from_the_map() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("p.gpkg");
    // Without a code field, areas are only numbered, yet rows still line up.
    let mut project = Project::create(&path, &map(&dir), &ReadOptions::default(), &Fields::Named(vec![])).unwrap();
    let original = dir.path().join("map.parquet");
    let wanted = Fields::Named(vec!["pop".into()]);
    project.add_fields(&original, None, None, &wanted).unwrap();
    let expected = Layer::read(&original, &options()).unwrap().numbers("pop").unwrap();
    assert_eq!(project.layer().unwrap().numbers("pop").unwrap(), expected);
    assert!(project.add_fields(&original, None, None, &wanted).is_err());
}

#[test]
fn a_different_map_is_matched_by_its_codes() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    // Another map with the same codes in reverse order.
    let other_dir = TempDir::new().unwrap();
    let other = grid_map(&other_dir, (0..SIDE * SIDE).rev().collect());
    let wanted = Fields::Named(vec!["fid".into()]);
    assert!(project.add_fields(&other, None, None, &wanted).is_err());
    project.add_fields(&other, Some("code"), None, &wanted).unwrap();
    let expected: Vec<f64> = (0..SIDE * SIDE).map(|i| (i * 7) as f64).collect();
    assert_eq!(project.layer().unwrap().numbers("fid_source").unwrap(), expected);
    let sources = project.sources().unwrap();
    assert_eq!((sources[1].kind.as_str(), sources[1].key.as_deref()), ("map", Some("code")));
}

#[test]
fn explorations_are_stored_and_agree_with_runs() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    assert!(project.explorations().unwrap().is_empty());
    let similar = Aim::SimilarValues { field: "pop".into(), per: None, log: false };
    let settings = Spec { criteria: vec![Criterion { aim: similar, weight: 1.0 }], ..spec("pop") };
    project.save_scenario("s", &settings).unwrap();
    let range = Range { lowest: 2, highest: 9, measure: Measure::Aic, shuffles: 3 };
    project.explore("s", &range, &Control::default()).unwrap();
    let found = project.explorations().unwrap().remove(0);
    assert_eq!((&found.scenario[..], &found.spec, &found.range), ("s", &settings, &range));
    assert_eq!(found.curve.points.len(), 8);
    assert!(found.suggested.is_some() && found.curve.lucky.is_some() && found.curve.points.iter().all(|p| p.evidence.is_some()));
    let run = project.run("s").unwrap();
    let score = project.runs().unwrap().into_iter().find(|r| r.id == run).unwrap().best_score;
    assert_eq!(found.curve.points.iter().find(|p| p.zones == settings.zones).unwrap().score, score);
}

#[test]
fn every_result_is_a_layer_that_joins_to_the_map() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    project.save_scenario("a", &spec("pop")).unwrap();
    let run = project.run("a").unwrap();
    let path = project.path().to_owned();
    let db = rusqlite::Connection::open(&path).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    for rank in 1..=5 {
        let name = if rank == 1 { format!("zones_run_{run}") } else { format!("zones_run_{run}_rank_{rank}") };
        let mut query = db.prepare(&format!("SELECT area_id, zone_id FROM {name} WHERE geom NOTNULL ORDER BY fid")).unwrap();
        let rows: Vec<(String, u32)> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, project.zoning(run, rank).unwrap());
        for table in ["gpkg_contents", "gpkg_geometry_columns"] {
            assert_eq!(count(&format!("SELECT count(*) FROM {table} WHERE table_name = '{name}'")), 1);
        }
    }
    // As an earlier version leaves it: only the best is a layer, and no index.
    let old = "DROP VIEW zones_run_1_rank_2; DROP VIEW zones_run_1_rank_5;
        DELETE FROM gpkg_geometry_columns WHERE table_name IN ('zones_run_1_rank_2', 'zones_run_1_rank_5');
        DELETE FROM gpkg_contents WHERE table_name IN ('zones_run_1_rank_2', 'zones_run_1_rank_5');";
    db.execute_batch(old).unwrap();
    project.run("a").unwrap();
    assert_eq!(count("SELECT count(*) FROM gpkg_contents"), 1 + 2 * 5);
    assert_eq!(count("SELECT count(*) FROM zones_run_1_rank_5"), SIDE * SIDE);
}

#[test]
fn the_spatial_index_finds_areas_and_does_not_block_new_fields() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    let db = rusqlite::Connection::open(project.path()).unwrap();
    let within = "SELECT count(*) FROM rtree_areas_geom WHERE maxx >= 0.2 AND minx <= 1.5 AND maxy >= 0.2 AND miny <= 0.5";
    assert_eq!(db.query_row(within, [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    let listed = "SELECT count(*) FROM gpkg_extensions WHERE table_name = 'areas' AND extension_name = 'gpkg_rtree_index'";
    assert_eq!(db.query_row(listed, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    project.add_fields(&csv(&dir, "code,extra\nA00,5\n"), Some("code"), None, &Fields::All).unwrap();
    assert!(project.field_names().unwrap().contains(&"extra".to_owned()));
}

#[test]
fn results_with_the_same_zones_are_all_kept_and_marked() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    project.save_scenario("a", &Spec { runs: 60, zones: 2, compactness: 1.0, ..spec("pop") }).unwrap();
    let run = project.run("a").unwrap();
    let solutions = project.solutions(run).unwrap();
    assert_eq!(solutions.len(), 60);
    // Zones as sets of areas, which is what a code stands for.
    let zones = |rank| {
        let zoning = project.zoning(run, rank).unwrap();
        let mut sets = vec![vec![]; 2];
        zoning.iter().enumerate().for_each(|(i, (_, z))| sets[*z as usize - 1].push(i));
        sets.sort();
        sets
    };
    let mut found: Vec<Vec<Vec<usize>>> = Vec::new();
    for s in &solutions {
        let own = zones(s.rank);
        let first = found.iter().position(|f| *f == own).map(|i| i as i64 + 1);
        assert_eq!(s.same_as, first);
        found.push(own);
    }
    let variety = project.runs().unwrap()[0].variety.unwrap();
    assert_eq!(variety.different, solutions.iter().filter(|s| s.same_as.is_none()).count());
    assert_eq!(variety.best, 1 + solutions.iter().filter(|s| s.same_as == Some(1)).count());
    assert!(variety.different > 1 && variety.different < 60 && variety.best > 1, "{variety:?}");

    // A project from before codes still opens, and its next run gets them.
    let path = project.path().to_owned();
    rusqlite::Connection::open(&path).unwrap().execute_batch("DROP TABLE zds_zoning_code").unwrap();
    assert_eq!(project.runs().unwrap()[0].variety, None);
    assert!(project.solutions(run).unwrap().iter().all(|s| s.same_as.is_none()));
    let again = project.run("a").unwrap();
    let runs = project.runs().unwrap();
    assert_eq!((runs[0].variety, runs[1].variety), (None, Some(variety)));
    assert_eq!(project.solutions(again).unwrap().iter().map(|s| s.same_as).collect::<Vec<_>>(), solutions.iter().map(|s| s.same_as).collect::<Vec<_>>());
}

#[test]
fn studies_are_stored_and_can_be_mapped_and_saved() {
    let dir = TempDir::new().unwrap();
    let cells: Vec<i64> = (0..SIDE * 2).collect();
    let mut project = Project::create(&dir.path().join("p.gpkg"), &grid_map(&dir, cells), &options(), &Fields::All).unwrap();
    assert!(project.studies().unwrap().is_empty() && project.study_zoning(1, "best", 1).is_err());
    let settings = spec("pop");
    project.save_scenario("s", &settings).unwrap();
    let question = Question {
        x: Some(Variable { field: "pop".into(), per: None }),
        y: Some(Variable { field: "fid_source".into(), per: Some("pop".into()) }),
        size: Some("pop".into()),
    };
    let id = project.study("s", &question, &Control::default()).unwrap();
    let path = project.path().to_owned();
    drop(project);
    let mut project = Project::open(&path).unwrap();
    let study = project.studies().unwrap().remove(0);
    let count = project.count_zonings(&settings, &Control::default()).unwrap().unwrap();
    assert_eq!((study.id, &study.scenario[..], &study.spec, &study.question), (id, "s", &settings, &question));
    let f = &study.findings;
    assert!(f.complete && f.proven && f.count == Some(count.to_string()) && f.studied as u128 == count);
    let db = rusqlite::Connection::open(&path).unwrap();
    let number = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(number("SELECT count(*) FROM zds_study_zoning WHERE kept = 'best'") as u128, count);
    // Layers show what the study says, and are listed for GIS programs.
    for kept in ["best", "lowest pearson", "highest pearson"] {
        let view = format!("zones_study_{id}_{}", kept.replace(' ', "_"));
        let mut query = db.prepare(&format!("SELECT zone_id - 1 FROM {view} WHERE geom NOTNULL ORDER BY fid")).unwrap();
        let rows: Vec<u32> = query.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, project.study_zoning(id, kept, 1).unwrap());
        assert_eq!(number(&format!("SELECT count(*) FROM gpkg_contents WHERE table_name = '{view}'")), 1);
    }
    // The same zoning has the same code as in a run.
    let run = project.run("s").unwrap();
    let best = "SELECT count(*) FROM zds_zoning_code r JOIN zds_study_zoning s USING (code) WHERE r.rank = 1 AND s.kept = 'best'";
    assert_eq!((run, number(best)), (1, 1));

    let out = dir.path().join("study.csv");
    project.export_study(id, &out).unwrap();
    let table = read_csv(&out).unwrap();
    assert_eq!(table[0].values.len() as i64, number("SELECT count(*) FROM zds_study_zoning"));
    assert_eq!(table.len(), 18);
    assert!(project.export_study(id, &path).is_err() && project.export_study(9, &out).is_err());
    let stored = |p: &Project| p.study_zoning(id, "best", 1).unwrap();
    let second = project.study("s", &question, &Control::default()).unwrap();
    assert_eq!(project.study_zoning(second, "best", 1).unwrap(), stored(&project));
    assert_eq!(project.studies().unwrap()[1].findings, study.findings);
}

#[test]
fn studies_of_several_numbers_of_zones_belong_together() {
    let dir = TempDir::new().unwrap();
    let cells: Vec<i64> = (0..SIDE * 2).collect();
    let mut project = Project::create(&dir.path().join("p.gpkg"), &grid_map(&dir, cells), &options(), &Fields::All).unwrap();
    let settings = Spec { fewest: 2, ..spec("pop") };
    project.save_scenario("s", &settings).unwrap();
    let question = Question { size: Some("pop".into()), ..Question::default() };
    let alone = project.study("s", &question, &Control::default()).unwrap();
    let path = project.path().to_owned();
    drop(project);

    // As version 0.8.0 left it.
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "ALTER TABLE zds_study DROP COLUMN series; ALTER TABLE zds_study_zoning DROP COLUMN pearson_weighted;
         ALTER TABLE zds_study_zoning DROP COLUMN slope_weighted;",
    )
    .unwrap();
    let mut project = Project::open(&path).unwrap();
    let old = project.studies().unwrap().remove(0);
    assert_eq!((old.id, old.series), (alone, None));
    let out = dir.path().join("study.csv");
    project.export_study(alone, &out).unwrap();
    let rows = |path: &std::path::Path| read_csv(path).unwrap()[0].values.len() as u64;
    let kept_alone = rows(&out);

    let first = settings.zones;
    let ids = project.study_scales("s", Some(first + 2), &question, &Control::default()).unwrap();
    let studies = project.studies().unwrap();
    assert_eq!((ids.len(), studies.len()), (3, 4));
    for (i, study) in studies[1..].iter().enumerate() {
        assert_eq!((study.id, study.series, study.spec.zones), (ids[i], Some(ids[0]), first + i));
        let count = project.count_zonings(&study.spec, &Control::default()).unwrap().unwrap();
        assert_eq!(study.findings.count, Some(count.to_string()));
    }
    // The first is the same as when studied alone, and the old one is unchanged.
    assert_eq!(studies[1].findings, old.findings);
    assert_eq!((studies[0].series, &studies[0].findings), (None, &old.findings));

    // Any of the three saves them all; the old one only itself.
    let kept: i64 = db.query_row("SELECT count(*) FROM zds_study_zoning WHERE study_id > ?1", [alone], |r| r.get(0)).unwrap();
    project.export_study(ids[1], &out).unwrap();
    assert_eq!(rows(&out), kept as u64);
    project.export_study(alone, &out).unwrap();
    assert_eq!(rows(&out), kept_alone);

    // One that cannot be done stores none of them, and says which it was.
    let error = project.study_scales("s", Some(cells_in(&project) + 1), &question, &Control::default()).unwrap_err();
    assert!(error.to_string().contains("zones: "), "{error}");
    assert!(project.study_scales("s", Some(first - 1), &question, &Control::default()).is_err());
    assert_eq!(project.studies().unwrap().len(), 4);
}

fn cells_in(project: &Project) -> usize {
    project.layer().unwrap().len()
}

#[test]
fn borders_are_estimated_as_a_study_counts_them() {
    let dir = TempDir::new().unwrap();
    let cells: Vec<i64> = (0..SIDE * 2).collect();
    let mut project = Project::create(&dir.path().join("p.gpkg"), &grid_map(&dir, cells), &options(), &Fields::All).unwrap();
    let settings = Spec { fewest: 2, compactness: 0.1, ..spec("pop") };
    project.save_scenario("s", &settings).unwrap();
    let study = project.study("s", &Question::default(), &Control::default()).unwrap();
    let run = project.run("s").unwrap();
    for percent in [5, 20] {
        let right = project.study_borders(study, percent).unwrap().unwrap();
        let found = project.run_borders(run, percent, 1, &Control::default()).unwrap();
        assert!(right.zonings.unwrap() >= 1 && found.doubt.unwrap() < 0.05);
        let share = |b: &zds_core::Borders, areas| b.borders.iter().find(|x| x.areas == areas).map_or(0.0, |x| x.share);
        for areas in right.borders.iter().chain(&found.borders).map(|b| b.areas) {
            assert!((share(&right, areas) - share(&found, areas)).abs() < 0.05, "{areas:?} within {percent}%");
        }
        assert_eq!(project.run_borders(run, percent, 1, &Control::default()).unwrap(), found, "the same every time");
    }
    assert!(project.study_borders(study, 0).is_err() && project.study_borders(study, 21).is_err());
    assert!(project.study_borders(99, 5).unwrap().is_none() && project.run_borders(99, 5, 1, &Control::default()).is_err());

    let borders = project.study_borders(study, 20).unwrap().unwrap();
    let out = dir.path().join("borders.csv");
    project.export_borders(&borders, &out).unwrap();
    assert_eq!(read_csv(&out).unwrap()[0].values.len(), borders.borders.len());
    let layer = project.layer().unwrap();
    let (_, text) = zds_core::borders::border_lines(&layer, &borders).unwrap();
    let lines: serde_json::Value = serde_json::from_str(&text).unwrap();
    // Cells of a grid share whole sides.
    let features = lines["features"].as_array().unwrap();
    assert_eq!(features.len(), borders.borders.len());
    assert!(features.iter().all(|f| !f["geometry"]["coordinates"].as_array().unwrap().is_empty()));
    let control = Control::default();
    control.cancel();
    assert!(project.run_borders(run, 5, 1, &control).is_err());
}

#[test]
fn estimated_sizes_are_close_to_what_the_file_grows_by() {
    use zds_core::size::{largest_study_bytes, run_bytes, study_bytes};
    let dir = TempDir::new().unwrap();
    let cells: Vec<i64> = (0..SIDE * 4).collect();
    let areas = cells.len();
    let mut project = Project::create(&dir.path().join("p.gpkg"), &grid_map(&dir, cells), &options(), &Fields::All).unwrap();
    let path = project.path().to_owned();
    let size = || fs::metadata(&path).unwrap().len();
    let close = |estimate: u64, real: u64| {
        let ratio = estimate as f64 / real as f64;
        assert!((0.75..1.33).contains(&ratio), "{estimate} estimated, {real} added");
    };
    let settings = Spec { fewest: 3, runs: 1000, ..spec("pop") };
    project.save_scenario("s", &settings).unwrap();
    // The first run also makes tables and the graph.
    project.run("s").unwrap();
    let before = size();
    project.run("s").unwrap();
    close(run_bytes(areas, 1000), size() - before);

    let variable = |field: &str| Some(Variable { field: field.into(), per: None });
    let question = Question { x: variable("pop"), y: variable("fid_source"), size: Some("pop".into()) };
    // All are kept with 7 zones, and a choice with 5.
    for (zones, all) in [(7, true), (5, false)] {
        let settings = Spec { zones, ..settings.clone() };
        project.save_scenario("s", &settings).unwrap();
        let count = project.count_zonings(&settings, &Control::default()).unwrap().unwrap();
        assert!(count > 1000 && (count <= 100_000) == all, "{count}");
        let before = size();
        project.study("s", &question, &Control::default()).unwrap();
        close(study_bytes(areas, Some(count)), size() - before);
        assert!(study_bytes(areas, Some(count)) <= largest_study_bytes(areas));
    }
}

#[test]
fn projects_are_copied_in_full_or_without_their_source_data() {
    use zds_core::share::{Lite, LiteKind};
    let dir = TempDir::new().unwrap();
    let cells: Vec<i64> = (0..SIDE * 2).collect();
    let map = grid_map(&dir, cells.clone());
    let mut project = Project::create(&dir.path().join("p.gpkg"), &map, &options(), &Fields::All).unwrap();
    let csv = dir.path().join("secret folder.csv");
    let rows: String = cells.iter().map(|i| format!("A{i:02},Confidential{i}\n")).collect();
    fs::write(&csv, format!("key,note\n{rows}")).unwrap();
    project.add_fields(&csv, Some("key"), None, &Fields::All).unwrap();
    let settings = Spec { fewest: 2, runs: 10, ..spec("pop") };
    project.save_scenario("s", &settings).unwrap();
    let run = project.run("s").unwrap();
    let study = project.study("s", &Question::default(), &Control::default()).unwrap();
    // A table that another program left in the file.
    let db = rusqlite::Connection::open(project.path()).unwrap();
    db.execute_batch("CREATE TABLE notes AS SELECT note FROM areas").unwrap();
    drop(db);
    let at = |name: &str| dir.path().join(name);
    let holds = |path: &std::path::Path, text: &str| fs::read(path).unwrap().windows(text.len()).any(|w| w == text.as_bytes());

    project.copy_full(&at("full.gpkg")).unwrap();
    let full = Project::open(&at("full.gpkg")).unwrap();
    assert_eq!(full.layer().unwrap().columns, project.layer().unwrap().columns);
    assert_eq!((full.lite().unwrap(), full.solutions(run).unwrap().len()), (None, 10));
    assert!(holds(&at("full.gpkg"), "Confidential7"));

    let lite = Lite { every_zoning: false, totals: Some((run, 1)) };
    project.copy_lite(&at("lite.gpkg"), &lite).unwrap();
    for text in ["Confidential", "secret folder\\", &dir.path().file_name().unwrap().to_string_lossy()] {
        assert!(!holds(&at("lite.gpkg"), text), "{text}");
    }
    let mut copy = Project::open(&at("lite.gpkg")).unwrap();
    let layer = copy.layer().unwrap();
    let original = project.layer().unwrap();
    assert!(layer.columns.is_empty() && layer.ids == original.ids && layer.shapes == original.shapes);
    assert_eq!(copy.lite().unwrap(), Some(LiteKind::BestZonings));
    assert_eq!(copy.solutions(run).unwrap().len(), 1);
    assert_eq!(copy.zoning(run, 1).unwrap(), project.zoning(run, 1).unwrap());
    assert_eq!(copy.study_zoning(study, "best", 1).unwrap(), project.study_zoning(study, "best", 1).unwrap());
    let summary = copy.studies().unwrap().remove(0);
    assert!(!summary.others && project.studies().unwrap()[0].others);
    assert_eq!(copy.study_borders(study, 5).unwrap(), project.study_borders(study, 5).unwrap());
    assert_eq!(copy.zone_totals(run, 1).unwrap(), project.zone_totals(run, 1).unwrap());
    // Layers for GIS programs are only those that still have something to show.
    let db = rusqlite::Connection::open(at("lite.gpkg")).unwrap();
    let names = |sql: &str| -> Vec<String> { db.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
    let layers = names("SELECT table_name FROM gpkg_contents ORDER BY table_name");
    assert_eq!(layers, ["areas", "zones_run_1", "zones_study_1_best"]);
    for layer in &layers {
        assert_eq!(db.query_row(&format!("SELECT count(*) FROM {layer}"), [], |r| r.get::<_, i64>(0)).unwrap(), cells.len() as i64);
    }
    assert_eq!(names("PRAGMA integrity_check"), ["ok"]);
    let number = |db: &rusqlite::Connection, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(number(&db, "PRAGMA application_id"), 0x4750_4B47);
    assert_eq!(number(&db, "SELECT count(*) FROM rtree_areas_geom"), cells.len() as i64);
    assert_eq!(number(&db, "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'"), 6);
    // Zones can still be saved, and whoever has the map file can put the data back.
    copy.export(run, 1, zds_core::Content::Zones, &at("zones.csv")).unwrap();
    copy.add_fields(&map, None, None, &Fields::All).unwrap();
    assert_eq!(copy.run("s").unwrap(), run + 1);

    project.copy_lite(&at("every.gpkg"), &Lite { every_zoning: true, totals: None }).unwrap();
    let every = Project::open(&at("every.gpkg")).unwrap();
    assert_eq!((every.lite().unwrap(), every.solutions(run).unwrap().len()), (Some(LiteKind::EveryZoning), 10));
    assert!(every.zone_totals(run, 1).is_err() && every.layer().unwrap().columns.is_empty());

    let small = project.small_totals(run, 1, 1e9).unwrap();
    assert_eq!((small.len(), &small[0].field[..], small[0].zones), (1, "pop", settings.zones));
    assert!(project.small_totals(run, 1, 1.0).unwrap().is_empty());
    assert_eq!(project.single_areas(run, 1).unwrap(), 0);
    project.save_scenario("one each", &Spec { zones: cells.len(), fewest: 1, runs: 1, ..spec("pop") }).unwrap();
    let each = project.run("one each").unwrap();
    assert_eq!(project.single_areas(each, 1).unwrap(), cells.len());
    // Projects are never replaced, and nothing is left behind.
    assert!(project.copy_full(&at("lite.gpkg")).is_err() && project.copy_lite(project.path(), &lite).is_err() && project.copy_full(&at("x.zip")).is_err());
    assert!(fs::read_dir(dir.path()).unwrap().all(|f| !f.unwrap().file_name().to_string_lossy().ends_with(".part")));
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// Two areas side by side, then a gap, an island, a gap and another island.
fn islands(dir: &TempDir) -> (Project, Layer) {
    let map = grid_map(dir, vec![0, 1, 3, 5]);
    let project = Project::create(&dir.path().join("p.gpkg"), &map, &options(), &Fields::All).unwrap();
    let layer = project.layer().unwrap();
    (project, layer)
}

#[test]
fn links_are_edited_by_hand() {
    let dir = TempDir::new().unwrap();
    let (mut project, layer) = islands(&dir);
    let edges = |project: &mut Project, spec: &ContiguitySpec| {
        let (graph, links) = project.graph(spec, &layer).unwrap();
        (graph.edges().map(|(a, b, _)| (a, b)).collect::<Vec<_>>(), links)
    };
    let mut spec = ContiguitySpec::default();
    // The order of the two areas does not matter.
    spec.edits = project.edit_link(&spec, &layer, (3, 0), true).unwrap();
    assert_eq!(spec.edits, LinkEdits { linked: pairs(&[("A00", "A05")]), unlinked: vec![] });
    assert_eq!(edges(&mut project, &spec), (vec![(0, 1), (0, 3)], vec![(0, 3)]));
    // Repeating it changes nothing, and nor does linking areas that touch.
    assert_eq!(project.edit_link(&spec, &layer, (0, 3), true).unwrap(), spec.edits);
    assert_eq!(project.edit_link(&spec, &layer, (0, 1), true).unwrap(), spec.edits);

    // Only the island that is still separate is linked automatically.
    spec.link_islands = true;
    let (all, links) = edges(&mut project, &spec);
    assert_eq!((all.len(), links.len()), (3, 2));
    let automatic = *links.iter().find(|&&l| l != (0, 3)).unwrap();
    assert!([(1, 2), (2, 3)].contains(&automatic), "{automatic:?}");
    // A removed link does not come back, whatever made it.
    spec.edits = project.edit_link(&spec, &layer, automatic, false).unwrap();
    assert_eq!(edges(&mut project, &spec), (vec![(0, 1), (0, 3)], vec![(0, 3)]));
    spec.edits = project.edit_link(&spec, &layer, (0, 1), false).unwrap();
    assert_eq!(edges(&mut project, &spec), (vec![(0, 3)], vec![(0, 3)]));
    assert_eq!(spec.edits.unlinked.len(), 2);
    // Linking areas again takes the removal back.
    spec.edits = project.edit_link(&spec, &layer, (0, 1), true).unwrap();
    spec.edits = project.edit_link(&spec, &layer, automatic, true).unwrap();
    spec.edits = project.edit_link(&spec, &layer, (0, 3), false).unwrap();
    assert!(spec.edits.linked.is_empty(), "{:?}", spec.edits);

    assert!(project.edit_link(&spec, &layer, (2, 2), true).is_err());
    assert!(project.edit_link(&spec, &layer, (0, 4), true).is_err());
    let unknown = ContiguitySpec { edits: LinkEdits { linked: pairs(&[("A00", "ZZ")]), unlinked: vec![] }, ..Default::default() };
    assert!(project.graph(&unknown, &layer).err().unwrap().to_string().contains("ZZ"));

    // Edits are kept for next time, but their graphs are not stored.
    project.save_link_edits(&spec.edits).unwrap();
    let project = Project::open(project.path()).unwrap();
    assert_eq!(project.link_edits().unwrap(), spec.edits);
    let db = rusqlite::Connection::open(project.path()).unwrap();
    let stored: i64 = db.query_row("SELECT count(*) FROM zds_contiguity WHERE settings LIKE '%edits%'", [], |r| r.get(0)).unwrap();
    assert_eq!(stored, 0);
}

#[test]
fn links_are_saved_and_loaded_as_files() {
    let dir = TempDir::new().unwrap();
    let (mut project, layer) = islands(&dir);
    let edges = |project: &mut Project, spec: &ContiguitySpec| -> Vec<_> { project.graph(spec, &layer).unwrap().0.edges().map(|(a, b, _)| (a, b)).collect() };
    let edits = LinkEdits { linked: pairs(&[("A00", "A05")]), unlinked: pairs(&[("A00", "A01")]) };
    let file = dir.path().join("links.csv");
    let edited = ContiguitySpec { edits, link_islands: true, ..Default::default() };
    let wanted = edges(&mut project, &edited);
    project.export_links(&edited, &layer, &file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("AreaID,NeighbourID,BorderLength,Kind\n") && text.contains("A00,A05,0,by hand\n") && text.contains(",island\n"), "{text}");

    // The same graph comes back whatever else is set, and edits before do not matter.
    for (link_islands, edits) in [(true, edited.edits.clone()), (false, LinkEdits::default()), (true, LinkEdits::default())] {
        let mut spec = ContiguitySpec { edits, link_islands, ..Default::default() };
        spec.edits = project.import_links(&spec, &layer, &file).unwrap();
        assert_eq!(edges(&mut project, &spec), wanted);
        assert_eq!(project.link_edits().unwrap(), spec.edits);
    }
    // A plain list, with pairs both ways and blank lines, as other programs write them.
    let before = project.link_edits().unwrap();
    let mut spec = ContiguitySpec::default();
    spec.edits = project.import_links(&spec, &layer, &csv(&dir, "a,b\r\nA00,A01\r\nA01,A00\r\nA03,A01\r\n\r\n")).unwrap();
    assert_eq!(spec.edits, LinkEdits { linked: pairs(&[("A01", "A03")]), unlinked: vec![] });
    // Files that do not fit change nothing.
    project.save_link_edits(&before).unwrap();
    for (text, why) in [("a,b\nA00,B7\n", "B7"), ("a,b\n", "no links"), ("a\nA00\n", "two columns")] {
        let e = project.import_links(&spec, &layer, &csv(&dir, text)).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
    assert_eq!(project.link_edits().unwrap(), before);
}

#[test]
fn a_run_uses_and_records_edited_links() {
    let dir = TempDir::new().unwrap();
    let (mut project, _) = islands(&dir);
    let edits = LinkEdits { linked: pairs(&[("A00", "A05"), ("A03", "A05")]), unlinked: pairs(&[("A00", "A01")]) };
    let contiguity = ContiguitySpec { edits, ..Default::default() };
    // A01 is on its own now, so two zones can only be drawn one way.
    let wanted = Spec { zones: 2, fewest: 1, contiguity, ..spec("pop") };
    project.save_scenario("linked", &wanted).unwrap();
    let run = project.run("linked").unwrap();
    let zone: Vec<_> = project.zoning(run, 1).unwrap().into_iter().map(|(_, z)| z).collect();
    assert!(zone[0] == zone[2] && zone[2] == zone[3] && zone[1] != zone[0], "{zone:?}");
    assert_eq!(project.runs().unwrap()[0].spec, wanted);
}

#[test]
fn settings_without_edits_read_and_write_as_before() {
    let old = r#"{"rule":"rook","tolerance":null,"link_islands":false}"#;
    let spec: ContiguitySpec = serde_json::from_str(old).unwrap();
    assert_eq!(spec, ContiguitySpec::default());
    assert_eq!(serde_json::to_string(&spec).unwrap(), old);
}

#[test]
fn points_for_links_lie_inside_areas() {
    let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b], [a, a]];
    assert_eq!(inner_point(&vec![vec![square(0.0, 2.0)], vec![square(10.0, 11.0)]]), [1.0, 1.0]);
    // The centre of a ring is in its hole.
    let mut hole = square(1.0, 9.0);
    hole.reverse();
    let [x, y] = inner_point(&vec![vec![square(0.0, 10.0), hole]]);
    assert!(y == 5.0 && (x == 0.5 || x == 9.5), "{x} {y}");
    // The centre of a C is in its mouth.
    let c = vec![[0.0, 0.0], [9.0, 0.0], [9.0, 1.0], [1.0, 1.0], [1.0, 9.0], [9.0, 9.0], [9.0, 10.0], [0.0, 10.0], [0.0, 0.0]];
    assert_eq!(inner_point(&vec![vec![c]]), [0.5, 5.0]);
}

#[test]
fn flows_are_kept_in_projects_and_their_copies() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    let file = csv(&dir, "from,to,count\nA00,A01,12\nA01,A00,3\nA05,A05,4\n");
    let options = FlowOptions::default();
    assert!(project.flow_sets().unwrap().is_empty());
    assert!(project.flows("2001").unwrap_err().to_string().contains("no flows"));
    project.add_flows("2001", &file, &options, false).unwrap();
    assert!(project.add_flows("2001", &file, &options, false).unwrap_err().to_string().contains("already"));
    let second = dir.path().join("second.csv");
    fs::write(&second, "from,to,count\nA00,A01,1\nA00,ZZ,1\n").unwrap();
    // Flows that need a decision do not replace good ones.
    assert!(project.add_flows("2001", &second, &options, true).is_err());
    assert_eq!(project.flows("2001").unwrap(), [(0, 1, 12.0), (1, 0, 3.0), (5, 5, 4.0)]);
    project.add_flows("2002", &second, &FlowOptions { leave_out: true, ..options.clone() }, false).unwrap();
    project.add_flows("2001", &second, &FlowOptions { leave_out: true, ..options }, true).unwrap();
    assert_eq!(project.flows("2001").unwrap(), [(0, 1, 1.0)]);
    let names: Vec<_> = project.flow_sets().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["2002", "2001"]);

    let (full, lite) = (dir.path().join("full.gpkg"), dir.path().join("lite.gpkg"));
    project.copy_full(&full).unwrap();
    project.copy_lite(&lite, &Default::default()).unwrap();
    assert_eq!(Project::open(&full).unwrap().flow_sets().unwrap().len(), 2);
    let lite = Project::open(&lite).unwrap();
    assert_eq!(lite.flows("2001").unwrap(), [(0, 1, 1.0)]);
    // Names of folders do not go with them.
    assert!(lite.flow_sets().unwrap().iter().all(|s| s.path == "second.csv"));
    // A file that data came from is not written over.
    assert!(project.export_links(&ContiguitySpec::default(), &project.layer().unwrap(), &second).is_err());
}

#[test]
fn migration_between_zones_agrees_with_adding_up_a_square_table() {
    let dir = TempDir::new().unwrap();
    let mut project = create(&dir);
    let n = (SIDE * SIDE) as usize;
    // Every third pair has movers, more in one direction than in the other.
    let movers = |a: usize, b: usize| if (a * 7 + b * 5).is_multiple_of(3) { ((a * 13 + b * 29) % 50) as f64 } else { 0.0 };
    let ids = project.layer().unwrap().ids;
    let mut text = "from,to,count\n".to_owned();
    for (a, b) in (0..n).flat_map(|a| (0..n).map(move |b| (a, b))) {
        text += &format!("{},{},{}\n", ids[a], ids[b], movers(a, b));
    }
    let options = FlowOptions { population: Some("pop".into()), ..Default::default() };
    project.add_flows("a", &csv(&dir, &text), &options, false).unwrap();
    project.save_scenario("s", &spec("pop")).unwrap();
    let run = project.run("s").unwrap();
    let zone_of: Vec<usize> = project.zoning(run, 1).unwrap().into_iter().map(|(_, z)| z as usize - 1).collect();
    let wanted = Wanted { flows: "a".into(), population: Some("pop".into()), least: 1.0, places: Places::Run { run, rank: 1 } };
    let found = project.migration(&wanted).unwrap();

    let mut table = [[0.0; 4]; 4];
    for (a, b) in (0..n).flat_map(|a| (0..n).map(move |b| (a, b))) {
        table[zone_of[a]][zone_of[b]] += movers(a, b);
    }
    let local = |key: &str| found.local.iter().find(|i| i.key == key).unwrap().values.iter().map(|v| v.unwrap()).collect::<Vec<_>>();
    let (mut net, mut total) = (0.0, 0.0);
    for z in 0..4 {
        let (out, into): (f64, f64) = ((0..4).filter(|&o| o != z).map(|o| table[z][o]).sum(), (0..4).filter(|&o| o != z).map(|o| table[o][z]).sum());
        assert_eq!((local("L_OutFlows")[z], local("L_InFlows")[z], local("L_IntFlow")[z]), (out, into, table[z][z]));
        net += (into - out).abs();
        total += out;
        // The middle of a zone is one of its own areas.
        assert_eq!(zone_of[found.middle[z] as usize], z);
    }
    let whole = |key: &str| found.system.iter().find(|i| i.key == key).unwrap().value.unwrap();
    assert_eq!((whole("G_TFlows"), whole("G_NM")), (total, net));
    assert!((whole("G_MEI") - 50.0 * net / total).abs() < 1e-9);
    let first = found.largest(1, None)[0];
    assert_eq!((first.2, first.3), (table[first.0 as usize][first.1 as usize], table[first.1 as usize][first.0 as usize]));
    assert!(found.largest(99, Some(2)).iter().all(|f| f.0 == 2 || f.1 == 2));

    // Saved files say the same.
    let file = |name: &str| dir.path().join(name);
    project.export_places(&found, false, &file("zones.parquet")).unwrap();
    let saved = Layer::read(&file("zones.parquet"), &ReadOptions { id_field: Some("ZoneID".into()), ..Default::default() }).unwrap();
    assert_eq!((saved.len(), saved.numbers("L_NMB").unwrap()), (4, local("L_NMB")));
    project.export_places(&found, true, &file("long.csv")).unwrap();
    assert_eq!(fs::read_to_string(file("long.csv")).unwrap().lines().count(), 1 + 4 * found.local.len());
    project.export_system(&found, &file("map.csv")).unwrap();
    assert!(fs::read_to_string(file("map.csv")).unwrap().contains(&format!("a,pop,Movers between zones,G_TFlows,{total},movers,")));
    project.export_flows(&found, Some(3), None, &file("flows.csv")).unwrap();
    let flows = fs::read_to_string(file("flows.csv")).unwrap();
    assert_eq!(flows.lines().nth(1).unwrap(), format!("{},{},{}", first.0 + 1, first.1 + 1, first.2));
    assert_eq!(flows.lines().count(), 4);
    assert!(project.export_system(&found, &file("map.gpkg")).is_err());

    project.set_flow_population("a", None).unwrap();
    assert_eq!(project.flow_set("a").unwrap().options.population, None);
    assert!(project.set_flow_population("a", Some("none such".into())).is_err());
    project.remove_flows("a").unwrap();
    assert!(project.flow_sets().unwrap().is_empty() && project.migration(&wanted).is_err());
}
