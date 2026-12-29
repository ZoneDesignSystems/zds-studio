//! How indicators change with the number of zones.

use std::{collections::HashMap, fs};
use tempfile::TempDir;
use zds_core::{
    ContiguitySpec, Control, Crs, Fields, Project, ReadOptions, Rule,
    flows::FlowOptions,
    interaction::{Decay, ModelSpec},
    migration::{Places, Wanted},
    scales::{Compared, ScaleSpec, Scales},
    share::Lite,
};

const SIDE: usize = 9;

/// A project with a square grid of areas and flows between all of them.
fn project(dir: &TempDir, side: usize) -> Project {
    let map = dir.path().join("map.shp");
    common::grid(&map, side);
    let mut project = Project::create(&dir.path().join("p.gpkg"), &map, &ReadOptions { id_field: Some("code".into()), crs: Some(Crs::from_epsg(27700).unwrap()), ..Default::default() }, &Fields::All).unwrap();
    let n = side * side;
    let mut text = String::from("origin,destination,movers\n");
    for a in 0..n {
        for b in 0..n {
            let apart = ((a / side).abs_diff(b / side) + (a % side).abs_diff(b % side)) as f64;
            text += &format!("a{a},a{b},{}\n", (300.0 * (1 + a * 5 % 7 + b * 3 % 4) as f64 / (1.0 + apart).powi(2)).round());
        }
    }
    let path = dir.path().join("flows.csv");
    fs::write(&path, text).unwrap();
    project.add_flows("f", &path, &FlowOptions::default(), false).unwrap();
    project
}

mod common {
    use std::path::Path;

    /// Square areas of 1 km with a code and a number of people.
    pub fn grid(path: &Path, side: usize) {
        use shapefile::{Point, Polygon, PolygonRing, dbase::{FieldValue, Record, TableWriterBuilder}};
        let table = TableWriterBuilder::new().add_character_field("code".try_into().unwrap(), 10).add_numeric_field("people".try_into().unwrap(), 12, 0);
        let mut writer = shapefile::Writer::from_path(path, table).unwrap();
        for a in 0..side * side {
            let (x, y) = ((a % side) as f64 * 1000.0, (a / side) as f64 * 1000.0);
            let ring = [(0.0, 0.0), (0.0, 1000.0), (1000.0, 1000.0), (1000.0, 0.0), (0.0, 0.0)].map(|(dx, dy)| Point::new(x + dx, y + dy));
            let mut record = Record::default();
            record.insert("code".into(), FieldValue::Character(Some(format!("a{a}"))));
            record.insert("people".into(), FieldValue::Numeric(Some((1000 + a * 37 % 400) as f64)));
            writer.write_shape_and_record(&Polygon::new(PolygonRing::Outer(ring.to_vec())), &record).unwrap();
        }
    }
}

fn contiguity() -> ContiguitySpec {
    ContiguitySpec { rule: Rule::Rook, tolerance: None, link_islands: false, edits: Default::default() }
}

fn random(from: usize, to: usize, step: usize, each: usize) -> ScaleSpec {
    ScaleSpec {
        flows: "f".into(),
        population: Some("people".into()),
        least: 1.0,
        model: Some(ModelSpec { decay: Decay::Power, inside: false, likely: false }),
        compared: Compared::Random { contiguity: contiguity(), from, to, step, each, seed: 5 },
    }
}

fn last(project: &Project) -> Scales {
    project.scales().unwrap().pop().unwrap()
}

/// Value of every zoning, by short name, zones and number.
fn values(project: &Project, id: i64, dir: &TempDir) -> HashMap<(String, usize, usize), f64> {
    let path = dir.path().join("values.csv");
    project.export_scale(id, true, &path).unwrap();
    let mut reader = csv::Reader::from_path(path).unwrap();
    let rows = reader.records().map(|r| r.unwrap()).filter(|r| !r[6].is_empty());
    rows.map(|r| ((r[5].to_string(), r[2].parse().unwrap(), r[3].parse().unwrap()), r[6].parse().unwrap())).collect()
}

#[test]
fn every_value_is_that_of_its_zoning() {
    let dir = TempDir::new().unwrap();
    let mut project = project(&dir, SIDE);
    let id = project.compare_scales(&random(5, 65, 20, 6), &Control::default()).unwrap();
    let (found, kept) = (last(&project), values(&project, id, &dir));
    assert!(!found.fair && found.every_value);
    assert_eq!(found.indicators[0].spreads.iter().map(|s| s.zones).collect::<Vec<_>>(), [5, 25, 45, 65]);
    let layer = project.layer().unwrap();
    let (flows, people) = (project.flows("f").unwrap(), layer.numbers("people").unwrap());
    let ground = zds_core::indicators::Ground::new(&layer).unwrap();
    for (zones, number) in [(5, 1), (5, 6), (25, 3), (65, 2)] {
        // Made again from the settings only.
        let zone_of = project.scale_zoning(id, zones, number).unwrap();
        let graph = contiguity().build(&layer).unwrap().0;
        zds_core::Partition::new(&graph, zone_of.clone(), zones).unwrap();
        let data = zds_core::indicators::Data { flows: &flows, ground: &ground, population: Some(&people), zone_of, zones, least: 1.0 };
        for i in zds_core::indicators::system(&data) {
            let Some(own) = kept.get(&(i.key.to_string(), zones, number)) else {
                assert!(["G_Pop", "G_Area", "G_PopD", "G_MeanMDAll", "G_MedMDAll"].contains(&i.key), "{}", i.key);
                continue;
            };
            assert!((own - i.value.unwrap()).abs() <= 1e-9 * own.abs(), "{} of {zones}/{number}: {own} and {:?}", i.key, i.value);
        }
    }
    // The summary is that of the values.
    for i in &found.indicators {
        for s in &i.spreads {
            let mut own: Vec<f64> = (1..=6).filter_map(|n| kept.get(&(i.key.clone(), s.zones, n)).copied()).collect();
            own.sort_by(f64::total_cmp);
            assert_eq!((s.zonings, s.defined), (6, own.len()));
            let mean = own.iter().sum::<f64>() / own.len() as f64;
            let near = |a: Option<f64>, b: f64| (a.unwrap() - b).abs() <= 1e-9 * b.abs().max(1e-9);
            assert!(near(s.mean, mean) && near(s.least, own[0]) && near(s.most, own[5]) && near(s.percentiles[2], (own[2] + own[3]) / 2.0), "{} {s:?}", i.key);
            // A quarter of the way from the second to the third of six.
            assert!(near(s.percentiles[1], own[1] + 0.25 * (own[2] - own[1])));
        }
    }
    // Fewer zones hide more moves.
    let intensity = found.indicators.iter().find(|i| i.key == "G_CMI").unwrap();
    assert!(intensity.spreads.windows(2).all(|w| w[0].most < w[1].least) && intensity.areas > intensity.spreads[3].most);
    let trend = intensity.trend.as_ref().unwrap();
    assert!(trend.from == 25 && trend.slope > 0.0);
    let line = |zones: f64| trend.start + trend.slope * zones.log10();
    let off: f64 = intensity.spreads[1..].iter().map(|s| s.mean.unwrap() - line(s.zones as f64)).sum();
    assert!(off.abs() < 1e-9, "the line goes through the middle: {off}");
}

#[test]
fn areas_have_the_values_of_the_usual_indicators_and_model() {
    let dir = TempDir::new().unwrap();
    let mut project = project(&dir, SIDE);
    project.compare_scales(&random(10, 10, 1, 1), &Control::default()).unwrap();
    let found = last(&project);
    let usual = project.migration(&Wanted { flows: "f".into(), population: Some("people".into()), least: 1.0, places: Places::Areas }).unwrap();
    let model = project.interaction(&usual, ModelSpec { decay: Decay::Power, inside: false, likely: false }, &Control::default()).unwrap();
    for i in &found.indicators {
        let own = match i.key.as_str() {
            "Beta" => model.beta,
            "R2" => model.r_squared,
            "Dissimilarity" => model.dissimilarity,
            key => usual.system.iter().find(|u| u.key == key).unwrap().value.unwrap(),
        };
        assert!((i.areas.unwrap() - own).abs() <= 1e-7 * own.abs(), "{}", i.key);
        assert!(i.trend.is_none(), "one number of zones has no slope");
    }
    // The same settings give the same values, whatever else is asked for.
    let id = project.compare_scales(&random(5, 15, 5, 3), &Control::default()).unwrap();
    let (one, more) = (values(&project, 1, &dir), values(&project, id, &dir));
    assert!(one.iter().all(|(at, v)| more[at] == *v));
}

#[test]
fn small_maps_get_fair_zonings() {
    let dir = TempDir::new().unwrap();
    let mut project = project(&dir, 3);
    let mut spec = random(2, 2, 1, 3000);
    spec.model = None;
    let id = project.compare_scales(&spec, &Control::default()).unwrap();
    assert!(last(&project).fair);
    // All zonings of 9 areas into 2 zones should come up about equally often.
    let mut seen: HashMap<Vec<u32>, usize> = HashMap::new();
    let layer = project.layer().unwrap();
    let count = zds_core::zonings::Zonings::new(&contiguity().build(&layer).unwrap().0, 2, 1, &Control::default()).unwrap().unwrap().count() as usize;
    for number in 1..=3000 {
        let zone_of = project.scale_zoning(id, 2, number).unwrap();
        *seen.entry(zone_of.iter().map(|z| u32::from(*z != zone_of[0])).collect()).or_default() += 1;
    }
    let expected = 3000.0 / count as f64;
    let chi: f64 = seen.values().map(|&n| (n as f64 - expected).powi(2) / expected).sum();
    // Far beyond this, chance is not to blame.
    assert!(seen.len() == count && chi < count as f64 + 5.0 * (2.0 * count as f64).sqrt(), "{} of {count}, {chi}", seen.len());
}

#[test]
fn comparisons_can_be_refused_cancelled_and_removed() {
    let dir = TempDir::new().unwrap();
    let mut project = project(&dir, SIDE);
    let mut refuse = |spec: &ScaleSpec| project.compare_scales(spec, &Control::default()).unwrap_err().to_string();
    assert!(refuse(&random(1, 10, 1, 1)).contains("from 2"));
    assert!(refuse(&random(5, 82, 1, 1)).contains("at most 81"));
    assert!(refuse(&random(5, 10, 0, 1)).contains("step"));
    assert!(refuse(&ScaleSpec { compared: Compared::Runs { runs: vec![4] }, ..random(5, 10, 1, 1) }).contains("no run 4"));
    let stopped = Control::default();
    stopped.cancel();
    assert!(project.compare_scales(&random(5, 10, 1, 1), &stopped).is_err() && project.scales().unwrap().is_empty());
    // Two zones cannot be modelled, but have indicators.
    let id = project.compare_scales(&random(2, 3, 1, 2), &Control::default()).unwrap();
    let found = last(&project);
    let beta = found.indicators.iter().find(|i| i.key == "Beta").unwrap();
    assert_eq!((beta.spreads[0].defined, beta.spreads[0].mean), (0, None));
    assert!(project.scale_zoning(id, 4, 1).is_err() && project.scale_zoning(id, 3, 3).is_err() && project.scale_zoning(9, 3, 1).is_err());
    project.remove_scale(id).unwrap();
    assert!(project.scales().unwrap().is_empty());
    // Comparisons go with their flows.
    project.compare_scales(&random(5, 5, 1, 2), &Control::default()).unwrap();
    project.remove_flows("f").unwrap();
    assert!(project.scales().unwrap().is_empty());
}

#[test]
fn lite_copies_lack_what_could_reveal_the_people_of_areas() {
    let dir = TempDir::new().unwrap();
    let mut project = project(&dir, SIDE);
    let id = project.compare_scales(&random(5, 25, 10, 4), &Control::default()).unwrap();
    let lite = |name: &str, every_zoning: bool| {
        let path = dir.path().join(name);
        project.copy_lite(&path, &Lite { every_zoning, totals: None }).unwrap();
        Project::open(&path).unwrap()
    };
    let best = lite("best.gpkg", false);
    let found = last(&best);
    assert!(!found.every_value && found.indicators.iter().all(|i| i.key != "G_MeanPopD") && found.indicators.len() == 20);
    assert!(best.export_scale(id, true, &dir.path().join("v.csv")).unwrap_err().to_string().contains("lite"));
    best.export_scale(id, false, &dir.path().join("s.csv")).unwrap();
    assert_eq!(last(&lite("every.gpkg", true)), last(&project));
}
