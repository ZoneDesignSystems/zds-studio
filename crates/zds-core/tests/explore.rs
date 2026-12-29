use rand::{SeedableRng, seq::SliceRandom};
use zds_core::{
    Aim, ContiguitySpec, Control, Criterion, Error, Evidence, Graph, Layer, Curve, Measure, Point, Range, Spec, design, explore, suggest,
    table::{Column, Value},
};

const SIDE: usize = 14;

fn grid() -> Graph {
    let across = (0..SIDE * SIDE).filter(|i| i % SIDE + 1 < SIDE).map(|i| (i as u32, i as u32 + 1, 1.0));
    let down = (0..SIDE * (SIDE - 1)).map(|i| (i as u32, (i + SIDE) as u32, 1.0));
    Graph::from_edges(SIDE * SIDE, across.chain(down))
}

/// Four quarters with means 0, 1, 2, 3 and evenly spread noise.
fn layer() -> Layer {
    let n = SIDE * SIDE;
    let noise = |seed| {
        let mut v: Vec<f64> = (0..n).map(|i| i as f64 / n as f64 - 0.5).collect();
        v.shuffle(&mut rand_chacha::ChaCha8Rng::seed_from_u64(seed));
        v
    };
    let quarter = |i: usize| (i % SIDE / (SIDE / 2) + 2 * (i / SIDE / (SIDE / 2))) as f64;
    let column = |name: &str, v: Vec<f64>| Column { name: name.into(), values: v.into_iter().map(Value::Number).collect() };
    let columns = vec![
        column("quarters", noise(1).iter().enumerate().map(|(i, e)| quarter(i) + e).collect()),
        column("noise", noise(2)),
        column("cases", noise(3).iter().enumerate().map(|(i, e)| (20.0 + 15.0 * quarter(i) + 8.0 * e).round()).collect()),
        column("people", vec![1000.0; n]),
    ];
    Layer { ids: (0..n).map(|i| i.to_string()).collect(), shapes: vec![], columns, crs: None, flows: vec![] }
}

fn similar(field: &str) -> Aim {
    Aim::SimilarValues { field: field.into(), per: None, log: false }
}

fn spec(aims: Vec<Aim>) -> Spec {
    let criteria = aims.into_iter().map(|aim| Criterion { aim, weight: 1.0 }).collect();
    Spec { criteria, zones: 1, compactness: 0.0, runs: 20, seed: 1, max_sweeps: 1000, contiguity: ContiguitySpec::default(), graphics_card: None, annealing: true, exact_groups: false, fewest: 1, balance: true }
}

fn range(measure: Measure) -> Range {
    Range { lowest: 1, highest: 40, measure, shuffles: 9 }
}

fn curve(aims: Vec<Aim>) -> Curve {
    explore(&layer(), &grid(), &spec(aims), &range(Measure::Bic), &Control::default()).unwrap()
}

// The suggestion is an estimate, so a little above the truth is accepted.
#[test]
fn about_the_real_number_of_zones_is_found() {
    let rate = Aim::SimilarRates { cases: "cases".into(), population: "people".into(), chi_square: false };
    for aim in [similar("quarters"), rate] {
        let curve = curve(vec![aim]);
        let best = suggest(&curve.points, Measure::Bic).unwrap().zones;
        assert!((4..=6).contains(&best), "{best}");
        assert_eq!(curve.lucky, Some(0));
    }
}

#[test]
fn noise_is_recognised() {
    let curve = curve(vec![similar("noise")]);
    let best = suggest(&curve.points, Measure::Bic).unwrap().zones;
    assert!(best <= 6, "{best}");
    assert!(curve.lucky.unwrap() > 0);
}

#[test]
fn curves_repeat_and_match_ordinary_runs() {
    let found = curve(vec![similar("quarters")]);
    assert_eq!(found, curve(vec![similar("quarters")]));
    let points = found.points;
    assert!(points.windows(2).all(|p| p[0].zones < p[1].zones));
    assert_eq!((points[0].zones, points.last().unwrap().zones), (1, 40));
    // The curve is the same with annealing on, as it is in these settings.
    let spec = Spec { zones: 4, annealing: false, ..spec(vec![similar("quarters")]) };
    let run = design(&grid(), &spec.objective(&layer()).unwrap(), &spec.settings()).unwrap();
    assert_eq!(run[0].score, points.iter().find(|p| p.zones == 4).unwrap().score);
}

#[test]
fn mixtures_get_a_curve_but_no_suggestion() {
    let Curve { points, lucky } = curve(vec![similar("quarters"), similar("noise")]);
    assert_eq!(lucky, None);
    assert!(points.len() > 10 && points.iter().all(|p| p.evidence.is_none()));
    assert_eq!(suggest(&points, Measure::Bic), None);
}

#[test]
fn bad_ranges_and_cancelling_are_handled() {
    let try_range = |lowest, highest, shuffles| {
        let range = Range { lowest, highest, measure: Measure::Bic, shuffles };
        explore(&layer(), &grid(), &spec(vec![similar("noise")]), &range, &Control::default())
    };
    assert!(try_range(0, 5, 9).is_err());
    assert!(try_range(5, 5, 9).is_err());
    assert!(try_range(2, SIDE * SIDE + 1, 9).is_err());
    assert!(try_range(2, 5, 1).is_err());
    let control = Control::default();
    control.cancel();
    let result = explore(&layer(), &grid(), &spec(vec![similar("noise")]), &range(Measure::Bic), &control);
    assert!(matches!(result, Err(Error::Cancelled)));
}

/// A curve that is lowest at 40 zones, with luck added to its points.
fn valley(luck: impl Fn(usize) -> f64) -> Vec<Point> {
    let zones = (0..28).map(|i| (2.0 * 200f64.powf(i as f64 / 27.0)).round() as usize);
    let point = |z: usize| {
        let bic = 300.0 * (z as f64 / 40.0).ln().powi(2) - 1000.0 + luck(z);
        Point { zones: z, score: 1.0, relative: vec![], border_length: 0.0, evidence: Some(Evidence { bic, aic: bic }) }
    };
    zones.map(point).collect()
}

#[test]
fn one_lucky_number_does_not_decide() {
    let smooth = suggest(&valley(|_| 0.0), Measure::Bic).unwrap();
    assert!((35..=46).contains(&smooth.zones), "{smooth:?}");
    assert!(smooth.to < 60 && smooth.from > 25, "little doubt without luck: {smooth:?}");
    let points = valley(|z| if (90..120).contains(&z) { -260.0 } else { 0.0 });
    let lowest = points.iter().min_by(|a, b| a.evidence.unwrap().bic.total_cmp(&b.evidence.unwrap().bic)).unwrap();
    assert!(lowest.zones >= 90);
    let lucky = suggest(&points, Measure::Bic).unwrap();
    assert!((28..=70).contains(&lucky.zones), "{lucky:?}");
    assert!(lucky.from <= 40 && lucky.to >= 40);
    // Without any gain over a single zone, no zones are suggested.
    let mut flat = valley(|_| 2000.0);
    flat[0] = Point { zones: 1, evidence: Some(Evidence { bic: 0.0, aic: 0.0 }), ..flat[0].clone() };
    assert_eq!(suggest(&flat, Measure::Bic).unwrap().zones, 1);
    // A handful of points is too few to smooth.
    assert_eq!(suggest(&valley(|_| 0.0)[..4], Measure::Bic).unwrap().zones, 4);
}
