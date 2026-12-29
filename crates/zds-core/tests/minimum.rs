use zds_core::{Graph, Objective, Settings, design, graphics_card};

const SIDE: u32 = 12;

fn grid() -> Graph {
    let edges = (0..SIDE * SIDE).flat_map(|u| {
        let right = (u % SIDE + 1 < SIDE).then_some((u, u + 1, 1.0));
        let below = (u + SIDE < SIDE * SIDE).then_some((u, u + SIDE, 1.0));
        right.into_iter().chain(below)
    });
    Graph::from_edges((SIDE * SIDE) as usize, edges.collect::<Vec<_>>())
}

fn settings(zones: usize, fewest: usize) -> Settings {
    Settings { zones, runs: 12, seed: 3, compactness: 0.1, max_sweeps: 1000, gpu: false, annealing: true, exact_groups: false, fewest, balance: true }
}

/// Mostly flat, with single areas that stand out and tempt a search to give
/// them zones of their own.
fn spiky() -> Vec<f64> {
    (0..SIDE * SIDE).map(|u| if u % 17 == 5 { 100.0 + f64::from(u) } else { f64::from(u * 7919 % 101) / 50.0 }).collect()
}

#[test]
fn no_zone_has_too_few_areas() {
    let graph = grid();
    let similar = Objective::homogeneity(&[spiky()]).unwrap();
    let equal = Objective::equality_squared(&spiky(), 10).unwrap();
    let mixed = Objective::weighted(vec![(similar.clone(), 1.0), (equal.clone(), 1.0)]).unwrap();
    let free = design(&graph, &similar, &settings(10, 1)).unwrap();
    assert!(free[0].partition.sizes().iter().any(|&s| s < 3), "the map does tempt");
    for objective in [&similar, &equal, &mixed] {
        for fewest in [2, 3, 8] {
            for gpu in [false, true] {
                if gpu && (graphics_card().is_none() || !std::ptr::eq(objective, &similar)) {
                    continue;
                }
                let found = design(&graph, objective, &Settings { gpu, ..settings(10, fewest) }).unwrap();
                assert_eq!(found.len(), 12);
                for o in &found {
                    o.partition.check(&graph).unwrap();
                    assert_eq!(o.partition.zones(), 10);
                    assert!(o.partition.sizes().iter().all(|&s| s as usize >= fewest), "{:?}", o.partition.sizes());
                }
            }
        }
    }
}

#[test]
fn tight_limits_are_met() {
    let graph = grid();
    let objective = Objective::homogeneity(&[spiky()]).unwrap();
    // 144 areas have room for at most 48 zones of 3, or 28 of 5.
    for (zones, fewest) in [(42, 3), (24, 5), (2, 70)] {
        for o in design(&graph, &objective, &settings(zones, fewest)).unwrap() {
            o.partition.check(&graph).unwrap();
            assert_eq!(o.partition.zones(), zones);
            assert!(o.partition.sizes().iter().all(|&s| s as usize >= fewest));
        }
    }
}

#[test]
fn impossible_limits_are_explained() {
    let objective = Objective::homogeneity(&[spiky()]).unwrap();
    let message = design(&grid(), &objective, &settings(49, 3)).unwrap_err().to_string();
    assert!(message.contains("room for 48 zones"), "{message}");
    // All areas touch only the middle one, so two zones of 2 cannot exist.
    let star = Graph::from_edges(6, (1..6).map(|u| (0, u, 1.0)).collect::<Vec<_>>());
    let values = Objective::homogeneity(&[(0..6).map(f64::from).collect()]).unwrap();
    let message = design(&star, &values, &settings(2, 2)).unwrap_err().to_string();
    assert!(message.contains("could not be made"), "{message}");
    // One area on its own cannot be part of a zone of 2.
    let island = Graph::from_edges(6, (1..5).map(|u| (u, u + 1, 1.0)).collect::<Vec<_>>());
    let message = design(&island, &values, &settings(2, 2)).unwrap_err().to_string();
    assert!(message.contains("1 separate pieces of the map have fewer than 2"), "{message}");
}
