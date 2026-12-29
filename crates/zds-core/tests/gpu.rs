//! These pass without checking anything on computers that have no suitable card.
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use zds_core::{
    Aim, ContiguitySpec, Control, Criterion, Graph, Layer, Measure, Objective, Range, Settings, Spec, design, explore, graphics_card,
    table::{Column, Value},
};

const SIDE: u32 = 40;

fn grid() -> Graph {
    let mut edges = Vec::new();
    for u in 0..SIDE * SIDE {
        if u % SIDE + 1 < SIDE {
            edges.push((u, u + 1, 1.0));
        }
        if u + SIDE < SIDE * SIDE {
            edges.push((u, u + SIDE, 1.0));
        }
    }
    Graph::from_edges((SIDE * SIDE) as usize, edges)
}

/// Which of 16 square blocks a cell is in.
fn block(u: u32) -> u32 {
    (u / SIDE) / 10 * 4 + (u % SIDE) / 10
}

fn settings(zones: usize, gpu: bool) -> Settings {
    Settings { zones, runs: 40, seed: 5, compactness: 0.1, max_sweeps: 1000, gpu, annealing: false, exact_groups: false, fewest: 1, balance: true }
}

fn compare(objective: &Objective, zones: usize) {
    if graphics_card().is_none() {
        eprintln!("no graphics card, so nothing was tested");
        return;
    }
    let graph = grid();
    let cpu = design(&graph, objective, &settings(zones, false)).unwrap();
    let gpu = design(&graph, objective, &settings(zones, true)).unwrap();
    assert_eq!(gpu.len(), 40);
    let mut runs: Vec<_> = gpu.iter().map(|o| o.run).collect();
    runs.sort_unstable();
    assert!(runs.into_iter().eq(0..40), "every start gives one zoning");
    assert!(gpu.windows(2).all(|w| w[0].combined <= w[1].combined));
    for o in &gpu {
        o.partition.check(&graph).unwrap();
        assert_eq!(o.partition.zones(), zones);
        assert!((o.score - o.partition.score(objective)).abs() <= 1e-9 * o.score.abs().max(1.0));
    }
    assert!(gpu[0].combined <= 1.05 * cpu[0].combined, "GPU {} CPU {}", gpu[0].combined, cpu[0].combined);
    let again = design(&graph, objective, &settings(zones, true)).unwrap();
    assert!(gpu.iter().zip(&again).all(|(a, b)| a.partition.zone_of() == b.partition.zone_of()), "repeatable");
}

#[test]
fn similar_values_are_as_good_as_on_the_cpu() {
    let mut rng = ChaCha8Rng::seed_from_u64(1);
    let values = (0..SIDE * SIDE).map(|u| f64::from(block(u) * 7 % 16) + rng.random::<f64>()).collect();
    let objective = Objective::homogeneity(&[values]).unwrap();
    compare(&objective, 16);
    compare(&objective, 300);
}

#[test]
fn rates_are_as_good_as_on_the_cpu() {
    let mut rng = ChaCha8Rng::seed_from_u64(2);
    // Some areas have no cases, and some have no people either.
    let population: Vec<f64> = (0..SIDE * SIDE).map(|u| if u % 97 == 0 { 0.0 } else { 100.0 + 5000.0 * rng.random::<f64>() }).collect();
    let cases: Vec<f64> = (0..SIDE * SIDE)
        .zip(&population)
        .map(|(u, p)| (p * f64::from(block(u) * 7 % 16) * 0.001 * (0.8 + 0.4 * rng.random::<f64>())).round())
        .collect();
    compare(&Objective::deviance(&cases, &population).unwrap(), 16);
}

#[test]
fn annealing_and_exact_groups_help_on_both() {
    if graphics_card().is_none() {
        return;
    }
    let graph = grid();
    let mut rng = ChaCha8Rng::seed_from_u64(3);
    let blocks: Vec<f64> = (0..SIDE * SIDE).map(|u| f64::from(block(u) * 7 % 16) + 8.0 * rng.random::<f64>()).collect();
    let periodic: Vec<f64> = (0..SIDE * SIDE).map(|u| f64::from((u * 7919) % 101)).collect();
    for values in [blocks, periodic] {
        let objective = Objective::homogeneity(&[values]).unwrap();
        for gpu in [false, true] {
            let plain = design(&graph, &objective, &settings(30, gpu)).unwrap();
            let annealed = design(&graph, &objective, &Settings { annealing: true, ..settings(30, gpu) }).unwrap();
            annealed.iter().for_each(|o| o.partition.check(&graph).unwrap());
            assert!(annealed[0].combined < plain[0].combined, "gpu {gpu}");
            let small = Settings { annealing: true, fewest: 3, ..settings(100, gpu) };
            let plain = design(&graph, &objective, &small).unwrap();
            let exact = design(&graph, &objective, &Settings { exact_groups: true, ..small }).unwrap();
            exact.iter().for_each(|o| o.partition.check(&graph).unwrap());
            assert!(exact[0].combined < plain[0].combined, "exact groups, gpu {gpu}");
        }
    }
}

#[test]
fn other_goals_are_refused() {
    let size = vec![1.0; (SIDE * SIDE) as usize];
    let equal = Objective::equality_squared(&size, 4).unwrap();
    let varied: Vec<f64> = (0..SIDE * SIDE).map(f64::from).collect();
    let mixed = Objective::weighted(vec![(equal.clone(), 1.0), (Objective::homogeneity(&[varied]).unwrap(), 1.0)]).unwrap();
    for objective in [equal, mixed] {
        assert!(design(&grid(), &objective, &settings(4, true)).is_err());
    }
}

#[test]
fn the_number_of_zones_does_not_depend_on_the_card() {
    let values = (0..SIDE * SIDE).map(|u| Value::Number(f64::from(block(u) * 7 % 16 + u * 7919 % 5))).collect();
    let layer = Layer {
        ids: (0..SIDE * SIDE).map(|u| u.to_string()).collect(),
        shapes: vec![],
        columns: vec![Column { name: "value".into(), values }],
        crs: None,
        flows: vec![],
    };
    let curve = |graphics_card| {
        let aim = Aim::SimilarValues { field: "value".into(), per: None, log: false };
        let spec = Spec {
            criteria: vec![Criterion { aim, weight: 1.0 }],
            zones: 1,
            compactness: 0.1,
            runs: 4,
            seed: 1,
            max_sweeps: 1000,
            contiguity: ContiguitySpec::default(),
            graphics_card,
            annealing: true,
            exact_groups: false,
            fewest: 3,
            balance: true,
        };
        let range = Range { lowest: 1, highest: 60, measure: Measure::Bic, shuffles: 2 };
        explore(&layer, &grid(), &spec, &range, &Control::default()).unwrap()
    };
    // A card that does not exist cannot matter either.
    assert_eq!(curve(None), curve(Some("any".into())));
}
