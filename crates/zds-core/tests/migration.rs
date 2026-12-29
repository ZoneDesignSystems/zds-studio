use std::{collections::HashMap, fs, path::PathBuf};
use tempfile::TempDir;
use zds_core::{
    Crs, Layer,
    flows::{Flow, FlowOptions, look_at_flows, read_flows},
    geometry::Shape,
    indicators::{Data, Ground, local, system},
    table::{Column, Value},
};

fn square(x: f64, y: f64, side: f64) -> Shape {
    vec![vec![vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side], [x, y]]]]
}

/// Three areas of 1, 1 and 4 km² in a row; their centres are 3 and 4 km apart.
fn map() -> Layer {
    let shapes = vec![square(0.0, 0.0, 1000.0), square(3000.0, 0.0, 1000.0), square(6500.0, -500.0, 2000.0)];
    let numbers = Column { name: "number".into(), values: vec![Value::Integer(1), Value::Integer(2), Value::Integer(3)] };
    Layer { ids: ["A", "B", "C"].map(String::from).into(), shapes, columns: vec![numbers], crs: Some(Crs::from_epsg(27700).unwrap()), flows: vec![] }
}

fn file(dir: &TempDir, text: &str) -> PathBuf {
    let path = dir.path().join("flows.csv");
    fs::write(&path, text).unwrap();
    path
}

const FLOWS: [Flow; 5] = [(0, 0, 50.0), (0, 1, 30.0), (0, 2, 10.0), (1, 0, 20.0), (2, 2, 40.0)];

#[test]
fn indicators_match_values_worked_out_by_hand() {
    let (layer, people) = (map(), [100.0, 200.0, 300.0]);
    let ground = Ground::new(&layer).unwrap();
    let data = Data::areas(&FLOWS, &ground, Some(&people));
    let found: HashMap<_, _> = system(&data).into_iter().map(|i| (i.key, i.value.unwrap())).collect();
    // Between areas: 30, 10, 20 and three zeros. Net: -20, +10, +10.
    let radius = |km2: f64| (km2 / std::f64::consts::PI).sqrt();
    let variance = (20f64.powi(2) + 10f64.powi(2) + 3.0 * 100.0) / 6.0;
    let shares = [0.5, 1.0 / 6.0, 1.0 / 3.0];
    let within = (50.0 * radius(1.0) + 40.0 * radius(4.0)) / 90.0;
    let expected = [
        ("G_Pop", 600.0), ("G_Area", 6.0), ("G_PopD", 100.0), ("G_MeanPopD", 125.0), ("G_TFlows", 60.0), ("G_MeanMF", 10.0), ("G_MedMF", 5.0),
        ("G_MaxMF", 30.0), ("G_MinMF", 0.0), ("G_CMI", 10.0), ("G_NM", 40.0), ("G_NMR", 100.0 * 20.0 / 600.0),
        ("G_MEI", 100.0 * 40.0 / 120.0), ("G_MeanMDBetween", (50.0 * 3.0 + 10.0 * 7.0) / 60.0), ("G_MedMDBetween", 3.0),
        ("G_MeanMDWithin", within), ("G_MedMDWithin", radius(1.0)),
        ("G_MeanMDAll", (220.0 + 90.0 * within) / 150.0), ("G_MedMDAll", radius(4.0)), ("G_CoV", variance.sqrt() / 10.0),
        ("G_IoC", 50.0), ("G_IoI", 0.5 * (1.0 / 3.0 + 0.0 + 1.0 / 6.0 + 0.5)), ("G_Theil", shares.iter().map(|s| s * (s * 6.0f64).ln()).sum()),
    ];
    assert_eq!(found.len(), expected.len());
    for (key, value) in expected {
        assert!((found[key] - value).abs() < 1e-9, "{key}: {} and not {value}", found[key]);
    }
    // The net rate is intensity times effectiveness.
    assert!((found["G_NMR"] - found["G_CMI"] * found["G_MEI"] / 100.0).abs() < 1e-12);

    let each: HashMap<_, _> = local(&data).into_iter().map(|i| (i.key, i.values)).collect();
    assert_eq!(each.len(), 31);
    let is = |key: &str, values: [Option<f64>; 3]| {
        for (a, b) in each[key].iter().zip(values) {
            assert!(a.is_some() == b.is_some() && (a.unwrap_or(0.0) - b.unwrap_or(0.0)).abs() < 1e-9, "{key}: {:?} and not {values:?}", each[key]);
        }
    };
    is("L_PopD", [Some(100.0), Some(200.0), Some(75.0)]);
    is("L_IntFlow", [Some(50.0), Some(0.0), Some(40.0)]);
    is("L_InFlows", [Some(20.0), Some(30.0), Some(10.0)]);
    is("L_OutFlows", [Some(40.0), Some(20.0), Some(0.0)]);
    // Losses stay below 0.
    is("L_NMB", [Some(-20.0), Some(10.0), Some(10.0)]);
    is("L_NMR", [Some(-20.0), Some(5.0), Some(10.0 / 3.0)]);
    is("L_MEI", [Some(-100.0 / 3.0), Some(20.0), Some(100.0)]);
    is("L_Churn", [Some(110.0), Some(50.0), Some(50.0)]);
    is("L_TurnR", [Some(60.0), Some(25.0), Some(10.0 / 3.0)]);
    is("L_IntRate", [Some(50.0), Some(0.0), Some(40.0 / 3.0)]);
    is("L_MedOutMF", [Some(20.0), Some(10.0), Some(0.0)]);
    is("L_MaxInMF", [Some(20.0), Some(30.0), Some(10.0)]);
    is("L_OutMeanMD", [Some((90.0 + 70.0) / 40.0), Some(3.0), None]);
    is("L_InMedMD", [Some(3.0), Some(3.0), Some(7.0)]);
    is("L_CoVi", [Some(0.5), Some(1.0), None]);
    is("L_IMIi", [Some(0.25), Some(0.5), None]);
    is("L_IoC", [Some(75.0), Some(50.0), Some(25.0)]);
}

#[test]
fn what_the_data_cannot_tell_is_left_out() {
    let layer = map();
    let ground = Ground::new(&layer).unwrap();
    let between: Vec<Flow> = FLOWS.into_iter().filter(|f| f.0 != f.1).collect();
    let found: HashMap<_, _> = system(&Data::areas(&between, &ground, None)).into_iter().map(|i| (i.key, i.value)).collect();
    for key in ["G_Pop", "G_PopD", "G_MeanPopD", "G_CMI", "G_NMR", "G_MeanMDWithin", "G_MedMDWithin", "G_MeanMDAll", "G_MedMDAll"] {
        assert_eq!(found[key], None, "{key}");
    }
    assert!(found["G_MEI"].is_some() && found["G_MeanMDBetween"].is_some());
    let each: HashMap<_, _> = local(&Data::areas(&between, &ground, None)).into_iter().map(|i| (i.key, i.values)).collect();
    assert!(each["L_Churn"].iter().chain(&each["L_IntFlow"]).all(Option::is_none));
    assert!(each["L_Turn"].iter().all(Option::is_some));
    // Nobody moved at all: totals are 0, and what divides by them is unknown.
    let none: HashMap<_, _> = system(&Data::areas(&[], &ground, None)).into_iter().map(|i| (i.key, i.value)).collect();
    assert_eq!((none["G_TFlows"], none["G_MedMF"], none["G_MEI"], none["G_Theil"]), (Some(0.0), Some(0.0), None, None));
}

#[test]
fn zones_add_up_the_flows_of_their_areas() {
    let (layer, people) = (map(), [100.0, 200.0, 300.0]);
    let ground = Ground::new(&layer).unwrap();
    // A and B make one zone.
    let data = Data { zone_of: vec![0, 0, 1], zones: 2, ..Data::areas(&FLOWS, &ground, Some(&people)) };
    let found: HashMap<_, _> = system(&data).into_iter().map(|i| (i.key, i.value.unwrap())).collect();
    assert_eq!((found["G_TFlows"], found["G_MinMF"], found["G_MeanMDBetween"]), (10.0, 0.0, 7.0));
    // The zone of A and B has 300 people on 2 km², and that of C 300 on 4.
    assert_eq!((found["G_PopD"], found["G_MeanPopD"]), (100.0, 112.5));
    // Everyone still moved as far as before.
    let areas: HashMap<_, _> = system(&Data::areas(&FLOWS, &ground, None)).into_iter().map(|i| (i.key, i.value)).collect();
    assert!((found["G_MeanMDAll"] - areas["G_MeanMDAll"].unwrap()).abs() < 1e-12);
    let inside = local(&data).into_iter().find(|i| i.key == "L_IntFlow").unwrap();
    assert_eq!(inside.values, [Some(100.0), Some(40.0)]);
}

#[test]
fn distances_follow_the_kind_of_coordinates() {
    let place = |x: f64, y: f64| square(x, y, 0.001);
    let at = |shapes: Vec<Shape>, crs: Option<i32>| {
        let ids = (0..shapes.len()).map(|i| i.to_string()).collect();
        Ground::new(&Layer { ids, shapes, columns: vec![], crs: crs.map(|c| Crs::from_epsg(c).unwrap()), flows: vec![] }).unwrap()
    };
    // London to Edinburgh is about 534 km.
    let globe = at(vec![place(-0.1276, 51.5072), place(-3.1883, 55.9533)], Some(4326));
    assert!((globe.distance(0, 1) - 534.0).abs() < 2.0, "{}", globe.distance(0, 1));
    // A square degree at the equator is about 12,364 km².
    let degree = at(vec![square(0.0, 0.0, 1.0)], Some(4326));
    assert!((degree.distance(0, 0) - (12364.0f64 / std::f64::consts::PI).sqrt()).abs() < 0.05, "{}", degree.distance(0, 0));
    // Web maps stretch the north: this is the same place as on the globe.
    let web = at(vec![square(-14204.0, 6711500.0, 10.0), square(-354920.0, 7547600.0, 10.0)], Some(3857));
    assert!((web.distance(0, 1) - 534.0).abs() < 2.0, "{}", web.distance(0, 1));
    // Feet are turned into km (EPSG:2263, New York), also when only the text of the system says so.
    let feet = at(vec![square(0.0, 0.0, 1.0), square(10000.0, 0.0, 1.0)], Some(2263));
    assert!((feet.distance(0, 1) - 3.048006).abs() < 1e-5 && feet.distance_unit == "km", "{}", feet.distance(0, 1));
    let own = r#"PROJCS["My grid",GEOGCS["G",UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],UNIT["foot",0.3048]]"#;
    let own = Layer { ids: vec!["a".into(), "b".into()], shapes: vec![place(0.0, 0.0), place(10000.0, 0.0)], columns: vec![], crs: Some(Crs::from_wkt(own)), flows: vec![] };
    assert!((Ground::new(&own).unwrap().distance(0, 1) - 3.048).abs() < 1e-9);
    let unknown = at(vec![square(0.0, 0.0, 1.0), square(5.0, 0.0, 1.0)], None);
    assert_eq!((unknown.distance(0, 1), unknown.distance_unit), (5.0, "map units"));
}

#[test]
fn flows_keep_their_direction() {
    let dir = TempDir::new().unwrap();
    let read = |text: &str, options: &FlowOptions| read_flows(&file(&dir, text), &map(), options).unwrap();
    let list = "from,to,count\nA,B,120\nB,A,80\nA,C,5\nC,C,7\nB,C,0\n";
    let (flows, report) = read(list, &FlowOptions::default());
    assert_eq!(flows, [(0, 1, 120.0), (0, 2, 5.0), (1, 0, 80.0), (2, 2, 7.0)]);
    assert_eq!((report.both_ways, report.one_way, report.inside_areas, report.between, report.inside), (1, 1, 1, 205.0, 7.0));
    assert_eq!(report.largest[0], ("A".into(), "B".into(), 120.0));
    let (swapped, _) = read(list, &FlowOptions { swap: true, ..Default::default() });
    assert_eq!(swapped, [(0, 1, 80.0), (1, 0, 120.0), (2, 0, 5.0), (2, 2, 7.0)]);

    // Columns may come in any order, with names of places between them.
    let other = "Count;Dest code;Dest name;Origin code;Origin name\n120;B;Bee;A;Ay\n80;A;Ay;B;Bee\n5;C;See;A;Ay\n7;C;See;C;See\n";
    assert_eq!(read(other, &FlowOptions::default()).0, flows);
    let chosen = FlowOptions { origin: Some("dest CODE".into()), destination: Some("Origin code".into()), ..Default::default() };
    assert_eq!(read(other, &chosen).0, swapped);
}

#[test]
fn square_tables_and_other_codes_are_read() {
    let dir = TempDir::new().unwrap();
    let read = |text: &str, options: &FlowOptions| read_flows(&file(&dir, text), &map(), options);
    let wanted = [(0, 1, 2220.0), (0, 2, 5.0), (1, 0, 80.0), (2, 2, 7.0)];
    let plain = FlowOptions::default();
    let (flows, report) = read("x,A,B,C\nA,0,\"2,220\",5\nB,80,0,0\nC,0,,7\n", &plain).unwrap();
    assert_eq!(flows, wanted);
    assert_eq!((report.columns, report.thousands, report.blanks), (None, 1, 1));
    // As the UK tables: a row and column of names, then numbers from another field.
    let numbers = FlowOptions { code_field: Some("number".into()), ..Default::default() };
    let named = ",Destination,Ay,Bee,See\nORIGIN,CodeID,1,2,3\nAy,1,0,2220,5\nBee,2,80,0,0\nSee,3,0,0,7\n";
    assert_eq!(read(named, &numbers).unwrap().0, wanted);
    // As the .flw files of the IMAGE Studio, where flows can look like codes too.
    let (small, report) = read("OriginId,DestId,Flow\n1,2,3\n2,1,1\n3,3,2\n", &numbers).unwrap();
    assert_eq!(small, [(0, 1, 3.0), (1, 0, 1.0), (2, 2, 2.0)]);
    assert!(report.columns.is_some());
    for (text, why) in [
        ("from,to,count\n1,2,3\n", "no column holds the codes"),
        ("from,to,count\nA,B,many\n", "not a number"),
        ("from,to,count\nA,B,1,2\n", "could not be read"),
        ("A,B,3\nB,A,4\n", "names of columns"),
        ("a,b,c,count\nA,B,C,3\n", "not clear which"),
    ] {
        let e = read(text, &plain).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
}

#[test]
fn a_map_can_be_a_small_part_of_a_square_table() {
    let dir = TempDir::new().unwrap();
    // Only A and B of ten places are on the map, and the column has one that the row lacks.
    let places = ["P", "Q", "A", "R", "S", "T", "B", "U", "V", "W"];
    let mut text = format!("name,code,{}\n", places.join(","));
    for (i, from) in places.iter().chain(&["X"]).enumerate() {
        text += &format!("Name,{from},{}\n", (0..10).map(|j| (100 * i + j).to_string()).collect::<Vec<_>>().join(","));
    }
    let leave = FlowOptions { leave_out: true, ..Default::default() };
    let (flows, report) = read_flows(&file(&dir, &text), &map(), &leave).unwrap();
    assert_eq!(flows, [(0, 0, 202.0), (0, 1, 206.0), (1, 0, 602.0), (1, 1, 606.0)]);
    assert!(report.columns.is_none());
    // A list in which few places are on the map is still no square table.
    let list = "from,to,count\nA,B,1\nP,Q,2\nQ,R,3\nR,S,4\nS,T,5\nT,U,6\nU,V,7\n";
    assert!(read_flows(&file(&dir, list), &map(), &leave).is_err());
}

#[test]
fn nothing_is_left_out_or_changed_unasked() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "from,from name,to,movers\nA,Ay,B,10\nA,Ay,B,5\n-8,Did not move,B,900\nA,Ay,W1,3\nX,,Y,2\nB,Bee,A,-0.5\n");
    let options = FlowOptions::default();
    let (_, report) = read_flows(&path, &map(), &options).unwrap();
    assert_eq!((report.total, report.between, report.arriving, report.leaving), (920.0, 15.0, 900.0, 3.0));
    let first = &report.outside[0];
    assert_eq!((&first.code[..], first.label.as_deref(), first.is_origin, first.movers), ("-8", Some("Did not move"), true, 900.0));
    assert_eq!((report.outside.len(), report.repeats, report.negatives, report.lowest), (4, 1, 1, -0.5));
    assert_eq!(report.problems(&options).len(), 3);
    let accept = FlowOptions { leave_out: true, add_repeats: true, zero_negatives: true, ..options };
    let (flows, report) = read_flows(&path, &map(), &accept).unwrap();
    assert!(report.problems(&accept).is_empty());
    assert_eq!(flows, [(0, 1, 15.0)]);
}

#[test]
fn a_first_look_finds_the_field_with_the_codes() {
    let dir = TempDir::new().unwrap();
    let look = |text: &str| look_at_flows(&file(&dir, text), &map(), &FlowOptions::default()).unwrap();
    let own = look("from,to,count\nA,B,1\nB,C,2\n");
    assert!(own.report.is_some() && own.code_field.is_none());
    let numbers = look("OriginId,DestId,Flow\n1,2,30\n2,3,10\n");
    assert_eq!((numbers.code_field.as_deref(), numbers.report.unwrap().between), (Some("number"), 40.0));
    let neither = look("from,to,count\nX,Y,1\n");
    assert!(neither.report.is_none() && neither.error.unwrap().contains("no column holds the codes"));
    assert_eq!(neither.columns, ["from", "to", "count"]);
}
