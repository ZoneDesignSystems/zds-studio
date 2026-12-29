//! Zones that keep moves inside them.

use std::{fs, path::Path};
use tempfile::TempDir;
use zds_core::{
    Aim, ContiguitySpec, Control, Criterion, Crs, Fields, Graph, Objective, Partition, Project, Question, Range, Measure, ReadOptions, Settings, Spec, design,
    flows::{Flow, FlowOptions, Kept}, share::Lite,
};

const SIDE: usize = 12;

fn grid(side: usize) -> Graph {
    let n = (side * side) as u32;
    let s = side as u32;
    let edges = (0..n).flat_map(move |u| {
        let right = (u % s + 1 < s).then_some((u, u + 1, 1.0));
        right.into_iter().chain((u + s < n).then_some((u, u + s, 1.0)))
    });
    Graph::from_edges(n as usize, edges.collect::<Vec<_>>())
}

/// Nine square regions of 16 areas. People mostly move within theirs.
fn region(u: usize) -> usize {
    u / SIDE / 4 * 3 + u % SIDE / 4
}

fn flows() -> Vec<Flow> {
    let n = SIDE * SIDE;
    (0..n * n).filter(|k| k / n != k % n).map(|k| {
        let (a, b) = (k / n, k % n);
        let movers = (1 + (a * 31 + b * 17) % 9) as f64;
        (a as u32, b as u32, if region(a) == region(b) { 10.0 * movers } else { movers })
    }).collect()
}

fn settings(zones: usize, fewest: usize) -> Settings {
    Settings { zones, runs: 20, seed: 3, compactness: 0.0, max_sweeps: 1000, gpu: false, annealing: true, exact_groups: true, fewest, balance: true }
}

#[test]
fn scores_are_those_of_the_formulas() {
    // Three areas in a row, the first two together: 6 of 10 move between them.
    let graph = Graph::from_edges(3, [(0, 1, 1.0), (1, 2, 1.0)]);
    let flows = [(0, 1, 4.0), (1, 0, 2.0), (1, 2, 1.0), (2, 0, 3.0), (2, 2, 50.0)];
    let zoning = Partition::new(&graph, vec![0, 0, 1], 2).unwrap();
    let score = |expected| zoning.score(&Objective::moves(3, &flows, expected).unwrap());
    assert!((score(false) - 0.4).abs() < 1e-12);
    // 7 leave areas of the first zone and 9 come to them; 3 and 1 for the other.
    assert!((score(true) - (1.0 - (0.6 - 0.63 - 0.03))).abs() < 1e-12, "{}", score(true));
    let kept = Kept::new(&flows, zoning.zone_of(), 2);
    assert_eq!((&kept.out[..], &kept.into[..], &kept.inside[..]), (&[7.0, 3.0][..], &[9.0, 1.0][..], &[6.0, 0.0][..]));
    let (inside, expected) = kept.shares();
    assert!((inside - 0.6).abs() < 1e-12 && (expected - 0.66).abs() < 1e-12);
    assert!(Objective::moves(3, &[(1, 1, 5.0)], true).is_err());
    assert!(Objective::moves(3, &[(0, 1, -5.0)], true).is_err());
}

#[test]
fn regions_that_people_move_within_are_found() {
    let (graph, flows) = (grid(SIDE), flows());
    let objective = Objective::moves(SIDE * SIDE, &flows, true).unwrap();
    for fewest in [1, 3] {
        let best = &design(&graph, &objective, &settings(9, fewest)).unwrap()[0];
        let zone_of = best.partition.zone_of();
        for a in 0..zone_of.len() {
            for b in 0..a {
                assert_eq!(zone_of[a] == zone_of[b], region(a) == region(b), "{a} {b}");
            }
        }
        assert!((best.partition.score(&objective) - best.score).abs() < 1e-12);
        // No single move is better, worked out from scratch.
        for unit in 0..graph.len() {
            for &n in graph.neighbours(unit as u32) {
                let mut labels = zone_of.to_vec();
                labels[unit] = labels[n as usize];
                if let Ok(moved) = Partition::new(&graph, labels, 9) {
                    assert!(moved.score(&objective) >= best.score - 1e-12);
                }
            }
        }
    }
    // The plain share of moves between zones prefers one huge zone.
    let plain = &design(&graph, &Objective::moves(SIDE * SIDE, &flows, false).unwrap(), &settings(9, 3)).unwrap()[0];
    let largest = *plain.partition.sizes().iter().max().unwrap();
    assert!(largest > 100, "{largest}");
}

/// A project on a grid of areas, with flows between all of them.
fn project(dir: &TempDir, side: usize) -> Project {
    use shapefile::{Point, Polygon, PolygonRing, dbase::{FieldValue, Record, TableWriterBuilder}};
    let map = dir.path().join("map.shp");
    let table = TableWriterBuilder::new().add_character_field("code".try_into().unwrap(), 10).add_numeric_field("people".try_into().unwrap(), 12, 0);
    let mut writer = shapefile::Writer::from_path(&map, table).unwrap();
    for a in 0..side * side {
        let (x, y) = ((a % side) as f64 * 1000.0, (a / side) as f64 * 1000.0);
        let ring = [(0.0, 0.0), (0.0, 1000.0), (1000.0, 1000.0), (1000.0, 0.0), (0.0, 0.0)].map(|(dx, dy)| Point::new(x + dx, y + dy));
        let mut record = Record::default();
        record.insert("code".into(), FieldValue::Character(Some(format!("a{a}"))));
        record.insert("people".into(), FieldValue::Numeric(Some((1000 + a * 37 % 400) as f64)));
        writer.write_shape_and_record(&Polygon::new(PolygonRing::Outer(ring.to_vec())), &record).unwrap();
    }
    drop(writer);
    let options = ReadOptions { id_field: Some("code".into()), crs: Some(Crs::from_epsg(27700).unwrap()), ..Default::default() };
    let mut project = Project::create(&dir.path().join("p.gpkg"), &map, &options, &Fields::All).unwrap();
    project.add_flows("f", &csv(dir.path(), side, 3), &FlowOptions::default(), false).unwrap();
    project
}

fn csv(folder: &Path, side: usize, salt: usize) -> std::path::PathBuf {
    let n = side * side;
    let mut text = String::from("origin,destination,movers\n");
    (0..n * n).for_each(|k| text += &format!("a{},a{},{}\n", k / n, k % n, 1 + (k / n * 7 + k % n * salt) % 13));
    let path = folder.join(format!("flows{salt}.csv"));
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn projects_design_with_flows_and_protect_them() {
    let dir = TempDir::new().unwrap();
    let mut project = project(&dir, 5);
    let aim = |flows: &str| Aim::MovesInside { flows: flows.into(), beyond_chance: true };
    let spec = |aim: Aim| Spec {
        criteria: vec![Criterion { aim, weight: 1.0 }, Criterion { aim: Aim::EqualTotals { field: "people".into(), squared: true }, weight: 0.5 }],
        zones: 4, compactness: 0.1, runs: 10, seed: 1, max_sweeps: 1000, contiguity: ContiguitySpec::default(),
        graphics_card: None, annealing: true, exact_groups: true, fewest: 2, balance: true,
    };
    project.save_scenario("s", &spec(aim("missing"))).unwrap();
    assert!(project.run("s").unwrap_err().to_string().contains("no flows called missing"));
    project.save_scenario("s", &spec(aim("f"))).unwrap();
    // Flows that only a scenario names can still be changed.
    project.add_flows("f", &csv(dir.path(), 5, 3), &FlowOptions::default(), true).unwrap();
    let run = project.run("s").unwrap();
    assert_eq!(project.relative_scores(run, 1).unwrap().len(), 2);
    let study = project.study("s", &Question::default(), &Control::default()).unwrap();
    let found = project.studies().unwrap().into_iter().find(|s| s.id == study).unwrap().findings;
    assert!(found.complete && found.best <= found.search + 1e-9);
    project.explore("s", &Range { lowest: 2, highest: 6, measure: Measure::Bic, shuffles: 0 }, &Control::default()).unwrap();
    let borders = project.run_borders(run, 5, 1, &Control::default()).unwrap();
    assert!(borders.borders.iter().any(|b| b.share > 0.0));
    // What the run achieved depends on its flows, so they stay as they are.
    for e in [project.add_flows("f", &csv(dir.path(), 5, 5), &FlowOptions::default(), true).unwrap_err(), project.remove_flows("f").unwrap_err()] {
        assert!(e.to_string().contains("run 1 was made with the flows f"), "{e}");
    }
    project.add_flows("g", &csv(dir.path(), 5, 5), &FlowOptions::default(), false).unwrap();
    project.remove_flows("g").unwrap();
    // Lite copies keep flows but not fields.
    let lite = dir.path().join("lite.gpkg");
    project.copy_lite(&lite, &Lite::default()).unwrap();
    assert_eq!(Project::open(&lite).unwrap().flows("f").unwrap(), project.flows("f").unwrap());
}
