use zds_core::{
    Aim, ContiguitySpec, Criterion, Graph, Layer, Objective, Outcome, Partition, Settings, Spec, advise, design,
    table::{Column, Value},
};

const SIDE: usize = 10;

fn grid(side: usize) -> Graph {
    let across = (0..side * side).filter(|i| i % side + 1 < side).map(|i| (i as u32, i as u32 + 1, 1.0));
    let down = (0..side * (side - 1)).map(|i| (i as u32, (i + side) as u32, 1.0));
    Graph::from_edges(side * side, across.chain(down))
}

/// Uneven but repeatable values.
fn values(n: usize, k: usize) -> Vec<f64> {
    (0..n).map(|i| 1.0 + ((i * i * (7 * k + 3) + i * (k + 5)) % 97) as f64).collect()
}

fn settings(zones: usize, runs: usize) -> Settings {
    Settings { zones, runs, seed: 4, compactness: 0.0, max_sweeps: 1000, gpu: false, annealing: false, exact_groups: false, fewest: 1, balance: true }
}

fn layer(columns: Vec<(&str, Vec<f64>)>) -> Layer {
    let units = columns[0].1.len();
    let columns = columns
        .into_iter()
        .map(|(name, v)| Column { name: name.into(), values: v.into_iter().map(Value::Number).collect() })
        .collect();
    Layer { ids: (1..=units).map(|i| i.to_string()).collect(), shapes: vec![], columns, crs: None, flows: vec![] }
}

fn similar(field: &str, per: Option<&str>, log: bool, weight: f64) -> Criterion {
    Criterion { aim: Aim::SimilarValues { field: field.into(), per: per.map(Into::into), log }, weight }
}

fn equal(field: &str, weight: f64) -> Criterion {
    Criterion { aim: Aim::EqualTotals { field: field.into(), squared: true }, weight }
}

fn spec(criteria: Vec<Criterion>) -> Spec {
    let contiguity = ContiguitySpec::default();
    Spec { criteria, zones: 8, compactness: 0.0, runs: 12, seed: 4, max_sweeps: 1000, contiguity, graphics_card: None, annealing: false, exact_groups: false, fewest: 1, balance: true }
}

fn best(layer: &Layer, criteria: Vec<Criterion>) -> Outcome {
    let spec = spec(criteria);
    design(&grid(SIDE), &spec.objective(layer).unwrap(), &spec.settings()).unwrap().remove(0)
}

#[test]
fn mixed_criteria_reach_the_true_optimum_on_small_maps() {
    // Every contiguous zoning of a 3x3 map into 3 zones.
    let graph = grid(3);
    let every: Vec<Partition> = (0..3u32.pow(9))
        .filter_map(|code| Partition::new(&graph, (0..9).map(|i| code / 3u32.pow(i) % 3).collect(), 3).ok())
        .collect();
    for k in 0..8 {
        let objective = Objective::weighted(vec![
            (Objective::equality_squared(&values(9, k), 3).unwrap(), 5.0),
            (Objective::homogeneity(&[values(9, k + 1)]).unwrap(), 3.0),
            (Objective::deviance(&values(9, k + 2), &values(9, k + 3)).unwrap(), 2.0),
        ])
        .unwrap();
        for balance in [false, true] {
            let found = &design(&graph, &objective, &Settings { balance, ..settings(3, 300) }).unwrap()[0];
            // Recover the scale of each criterion from the result, then judge every
            // zoning on it independently of the search.
            let scale: Vec<f64> = found.relative.iter().zip(&found.scores).map(|(r, s)| r / s).collect();
            let relative = |p: &Partition| -> Vec<f64> { p.scores(&objective).iter().zip(&scale).map(|(s, k)| s * k).collect() };
            let mut weights = [0.5, 0.3, 0.2];
            if balance {
                for (i, w) in weights.iter_mut().enumerate() {
                    let alone = every.iter().map(|p| relative(p)[i]).fold(f64::INFINITY, f64::min);
                    assert!((found.alone[i] - alone).abs() < 1e-9, "the short search finds the best of each criterion");
                    *w /= 1.0 - alone;
                }
                let total: f64 = weights.iter().sum();
                weights.iter_mut().for_each(|w| *w /= total);
            }
            let judge = |p: &Partition| -> f64 { relative(p).iter().zip(weights).map(|(r, w)| r * w).sum() };
            let optimum = every.iter().map(judge).fold(f64::INFINITY, f64::min);
            assert!((judge(&found.partition) - optimum).abs() < 1e-9);
            assert!((found.score - optimum).abs() < 1e-9);
        }
    }
}

#[test]
fn the_units_of_a_variable_do_not_matter() {
    let data = |factor: f64| {
        layer(vec![("a", values(100, 1)), ("b", values(100, 2).iter().map(|v| v * factor).collect())])
    };
    let run = |factor| best(&data(factor), vec![equal("a", 1.0), similar("b", None, false, 1.0)]);
    // A power of two keeps the arithmetic exact, so zonings can be compared.
    assert_eq!(run(1.0).partition.zone_of(), run(1024.0).partition.zone_of());
}

#[test]
fn weights_steer_the_result_and_only_their_proportions_count() {
    let data = layer(vec![("a", values(100, 1)), ("b", values(100, 2))]);
    let run = |a: f64, b: f64| best(&data, vec![similar("a", None, false, a), similar("b", None, false, b)]);
    let (towards_a, towards_b) = (run(90.0, 10.0), run(10.0, 90.0));
    assert!(towards_a.relative[0] < towards_b.relative[0]);
    assert!(towards_a.relative[1] > towards_b.relative[1]);
    assert_eq!(run(1.0, 3.0).partition.zone_of(), run(25.0, 75.0).partition.zone_of());
    // Zero weight is the same as leaving a criterion out, but it is still scored.
    let alone = best(&data, vec![similar("a", None, false, 1.0)]);
    let ignored = run(1.0, 0.0);
    assert_eq!(alone.partition.zone_of(), ignored.partition.zone_of());
    assert_eq!(ignored.scores.len(), 2);
}

#[test]
fn unusable_weights_and_values_are_refused() {
    let data = layer(vec![("a", values(100, 1)), ("zero", vec![0.0; 100]), ("minus", vec![-1.0; 100])]);
    let fails = |criteria| spec(criteria).objective(&data).is_err();
    assert!(fails(vec![]));
    assert!(fails(vec![equal("a", 0.0)]));
    assert!(fails(vec![equal("a", 1.0), equal("a", -1.0)]));
    assert!(fails(vec![equal("a", f64::NAN)]));
    assert!(fails(vec![similar("a", Some("zero"), false, 1.0)]));
    assert!(fails(vec![similar("minus", None, true, 1.0)]));
    assert!(fails(vec![similar("zero", None, false, 1.0)]));
}

#[test]
fn values_can_be_divided_and_logged() {
    let (count, base) = (values(100, 1), values(100, 2));
    let ready: Vec<f64> = count.iter().zip(&base).map(|(c, b)| (c / b).ln()).collect();
    let data = layer(vec![("count", count), ("base", base), ("ready", ready)]);
    let by_option = best(&data, vec![similar("count", Some("base"), true, 1.0)]);
    let by_hand = best(&data, vec![similar("ready", None, false, 1.0)]);
    assert_eq!(by_option.partition.zone_of(), by_hand.partition.zone_of());
}

#[test]
fn overlapping_and_skewed_criteria_are_pointed_out() {
    let a = values(100, 1);
    let opposite: Vec<f64> = a.iter().map(|v| 500.0 - 2.0 * v).collect();
    let mut spiky = vec![1.0; 100];
    spiky[3] = 1000.0;
    let data = layer(vec![("a", a), ("b", values(100, 2)), ("opposite", opposite), ("spiky", spiky)]);
    let advice = advise(
        &data,
        &[
            similar("a", None, false, 1.0),
            similar("b", None, false, 1.0),
            similar("opposite", None, false, 1.0),
            similar("spiky", None, false, 1.0),
            similar("spiky", None, true, 1.0),
            equal("a", 1.0),
            similar("not there", None, false, 1.0),
        ],
    );
    let pairs: Vec<_> = advice.overlaps.iter().map(|o| (o.0, o.1)).collect();
    // Totals of "a" are not compared with values of "a": they ask for
    // different things.
    assert_eq!(pairs, [(0, 2), (3, 4)]);
    assert!((advice.overlaps[0].2 + 1.0).abs() < 1e-9);
    assert_eq!(advice.skewed, [3]);
}

#[test]
fn settings_saved_by_the_first_version_still_open() {
    // They keep the plain weights that they were made with.
    let spec = |criteria| Spec { balance: false, ..spec(criteria) };
    let saved = |goal: &str| {
        serde_json::from_str::<Spec>(&format!(
            r#"{{"goal":{goal},"zones":8,"compactness":0.0,"runs":12,"seed":4,"max_sweeps":1000,
                "contiguity":{{"rule":"rook","tolerance":null,"link_islands":false}}}}"#
        ))
        .unwrap()
    };
    assert_eq!(saved(r#"{"objective":"equality-squared","size":"a"}"#), spec(vec![equal("a", 1.0)]));
    assert_eq!(
        saved(r#"{"objective":"homogeneity","variables":["a","b"]}"#),
        spec(vec![similar("a", None, false, 1.0), similar("b", None, false, 1.0)])
    );
    let current = spec(vec![equal("a", 2.0), similar("b", Some("a"), true, 1.0)]);
    assert_eq!(serde_json::from_str::<Spec>(&serde_json::to_string(&current).unwrap()).unwrap(), current);
}
