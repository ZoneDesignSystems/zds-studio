use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use zds_core::{Graph, Objective, Partition, Rule, Settings, build_graph, design, geometry::Ring, link_islands};

fn square(x: f64, y: f64, w: f64, h: f64) -> Vec<Ring> {
    vec![vec![[x, y], [x, y + h], [x + w, y + h], [x + w, y], [x, y]]]
}

fn grid(side: usize) -> Vec<Vec<Ring>> {
    (0..side * side).map(|i| square((i % side) as f64, (i / side) as f64, 1.0, 1.0)).collect()
}

fn settings(zones: usize, runs: usize) -> Settings {
    Settings { zones, runs, seed: 7, compactness: 0.0, max_sweeps: 1000, gpu: false, annealing: false, exact_groups: false, fewest: 1, balance: true }
}

fn values(n: usize, seed: u64) -> Vec<f64> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    (0..n).map(|_| rng.random_range(1..100) as f64).collect()
}

/// Every partition into `zones` contiguous zones, by plain enumeration of
/// labels in order of first appearance.
fn all_partitions(graph: &Graph, zones: usize) -> Vec<Partition> {
    fn extend(labels: &mut Vec<u32>, used: u32, graph: &Graph, zones: usize, out: &mut Vec<Partition>) {
        if labels.len() == graph.len() {
            out.extend(Partition::new(graph, labels.clone(), zones).ok());
            return;
        }
        for z in 0..(used + 1).min(zones as u32) {
            labels.push(z);
            extend(labels, used.max(z + 1), graph, zones, out);
            labels.pop();
        }
    }
    let mut out = Vec::new();
    extend(&mut Vec::new(), 0, graph, zones, &mut out);
    out
}

#[test]
fn rook_and_queen_on_a_grid() {
    let rook = build_graph(&grid(4), Rule::Rook, None).unwrap();
    let queen = build_graph(&grid(4), Rule::Queen, None).unwrap();
    assert_eq!(rook.edge_count(), 24);
    assert_eq!(queen.edge_count(), 24 + 18);
    assert!(rook.edges().all(|(_, _, border)| (border - 1.0).abs() < 1e-9));
}

#[test]
fn finds_borders_digitised_with_different_vertices() {
    // One tall unit beside two short ones: no segment is shared exactly.
    let units = [square(0.0, 0.0, 1.0, 2.0), square(1.0, 0.0, 1.0, 1.0), square(1.0, 1.0, 1.0, 1.0)];
    for rule in [Rule::Rook, Rule::Queen] {
        let edges: Vec<_> = build_graph(&units, rule, None).unwrap().edges().collect();
        assert_eq!(edges.iter().map(|e| (e.0, e.1)).collect::<Vec<_>>(), [(0, 1), (0, 2), (1, 2)]);
        assert!(edges.iter().all(|e| (e.2 - 1.0).abs() < 1e-6), "{edges:?}");
    }
}

#[test]
fn islands_are_linked_to_the_nearest_unit() {
    let units = [square(0.0, 0.0, 1.0, 1.0), square(1.0, 0.0, 1.0, 1.0), square(2.5, 0.0, 1.0, 1.0), square(9.0, 0.0, 1.0, 1.0)];
    let graph = build_graph(&units, Rule::Rook, None).unwrap();
    assert_eq!(graph.components().len(), 3);
    let (linked, links) = link_islands(&graph, &units);
    assert_eq!(linked.components().len(), 1);
    let mut links: Vec<_> = links.into_iter().map(|(a, b)| (a.min(b), a.max(b))).collect();
    links.sort();
    assert_eq!(links, [(1, 2), (2, 3)]);
}

#[test]
fn enumeration_matches_known_counts() {
    // Counts from the independent frontier method on a 3x3 grid.
    let graph = build_graph(&grid(3), Rule::Rook, None).unwrap();
    let counts: Vec<_> = (1..=6).map(|k| all_partitions(&graph, k).len()).collect();
    assert_eq!(counts, [1, 53, 258, 440, 395, 208]);
}

#[test]
fn search_reaches_the_true_optimum_on_small_maps() {
    let graph = build_graph(&grid(3), Rule::Rook, None).unwrap();
    for seed in 0..10 {
        let (a, b) = (values(9, seed), values(9, seed + 100));
        let cases: Vec<f64> = a.iter().map(|v| (v / 10.0).floor()).collect();
        for zones in 2..=4 {
            let every = all_partitions(&graph, zones);
            for objective in [
                Objective::equality_absolute(&a, zones).unwrap(),
                Objective::equality_squared(&a, zones).unwrap(),
                Objective::homogeneity(&[a.clone(), b.clone()]).unwrap(),
                Objective::deviance(&cases, &b).unwrap(),
                Objective::chi_square(&cases, &b).unwrap(),
            ] {
                let optimum = every.iter().map(|p| p.score(&objective)).fold(f64::INFINITY, f64::min);
                let best = &design(&graph, &objective, &settings(zones, 200)).unwrap()[0];
                assert!((best.score - optimum).abs() < 1e-6, "{} against {optimum}", best.score);
            }
        }
    }
}

#[test]
fn objectives_match_their_formulas() {
    let graph = build_graph(&grid(2), Rule::Rook, None).unwrap();
    let zoning = Partition::new(&graph, vec![0, 0, 1, 1], 2).unwrap();
    let close = |objective: Objective, expected: f64| {
        let got = zoning.score(&objective);
        assert!((got - expected).abs() < 1e-9, "{got} against {expected}");
    };
    let size = [10.0, 20.0, 30.0, 40.0];
    close(Objective::equality_absolute(&size, 2).unwrap(), 40.0);
    close(Objective::equality_squared(&size, 2).unwrap(), 800.0);
    // Variance is 125; each zone's raw sum of squares is 50.
    close(Objective::homogeneity(&[size.to_vec()]).unwrap(), 100.0 / 125.0);
    let (cases, people) = ([0.0, 3.0, 5.0, 2.0], [100.0, 200.0, 100.0, 150.0]);
    let expected = [1.0, 2.0, 2.8, 4.2];
    let pairs = || cases.iter().zip(expected);
    close(
        Objective::deviance(&cases, &people).unwrap(),
        2.0 * pairs().map(|(&o, e): (&f64, f64)| if o > 0.0 { o * (o / e).ln() } else { 0.0 }).sum::<f64>(),
    );
    close(Objective::chi_square(&cases, &people).unwrap(), pairs().map(|(o, e)| (o - e).powi(2) / e).sum());
}

#[test]
fn results_are_valid_repeatable_and_locally_optimal() {
    let graph = build_graph(&grid(12), Rule::Rook, None).unwrap();
    let objective = Objective::equality_squared(&values(144, 3), 10).unwrap();
    let first = design(&graph, &objective, &settings(10, 8)).unwrap();
    let second = design(&graph, &objective, &settings(10, 8)).unwrap();
    for (a, b) in first.iter().zip(&second) {
        assert_eq!((a.run, a.partition.zone_of()), (b.run, b.partition.zone_of()));
        assert!(a.converged);
        a.partition.check(&graph).unwrap();
        // Try every single-unit move from scratch: none may be an improvement.
        // This also checks the fast contiguity test on real shapes.
        for unit in 0..graph.len() {
            for &n in graph.neighbours(unit as u32) {
                let mut labels = a.partition.zone_of().to_vec();
                labels[unit] = labels[n as usize];
                if let Ok(moved) = Partition::new(&graph, labels, 10) {
                    assert!(moved.score(&objective) >= a.score - 1e-6);
                }
            }
        }
    }
}

#[test]
fn a_ring_shaped_zone_can_lose_a_unit() {
    // A ring around a central zone stays whole without one of its units, which
    // perimeter-only checks can miss. The optimum is the centre plus one side unit.
    let graph = build_graph(&grid(3), Rule::Rook, None).unwrap();
    let mut size = vec![1.0; 9];
    size[4] = 6.0;
    let best = &design(&graph, &Objective::equality_absolute(&size, 2).unwrap(), &settings(2, 50)).unwrap()[0];
    assert!(best.score < 1e-9);
    best.partition.check(&graph).unwrap();
}

#[test]
fn compactness_shortens_borders() {
    let graph = build_graph(&grid(15), Rule::Rook, None).unwrap();
    let objective = Objective::equality_squared(&values(225, 5), 9).unwrap();
    let plain = &design(&graph, &objective, &settings(9, 10)).unwrap()[0];
    let shaped = &design(&graph, &objective, &Settings { compactness: 1.0, ..settings(9, 10) }).unwrap()[0];
    assert!(shaped.cut < plain.cut, "{} against {}", shaped.cut, plain.cut);
}

#[test]
fn impossible_requests_are_refused() {
    let units = [square(0.0, 0.0, 1.0, 1.0), square(5.0, 0.0, 1.0, 1.0)];
    let graph = build_graph(&units, Rule::Rook, None).unwrap();
    let objective = Objective::equality_absolute(&[1.0, 1.0], 1).unwrap();
    for zones in [0, 1, 3] {
        assert!(design(&graph, &objective, &settings(zones, 1)).is_err());
    }
    assert!(Objective::deviance(&[1.0], &[0.0]).is_err());
    assert!(Partition::new(&graph, vec![0, 0], 1).is_err());
}

#[test]
fn a_light_shape_weight_does_not_swamp_the_objective() {
    let graph = build_graph(&grid(40), Rule::Rook, None).unwrap();
    let size = values(1600, 11);
    for objective in [Objective::equality_absolute(&size, 40).unwrap(), Objective::equality_squared(&size, 40).unwrap()] {
        let random = Partition::random(&graph, 40, &mut ChaCha8Rng::seed_from_u64(1)).unwrap().score(&objective);
        let best = &design(&graph, &objective, &Settings { compactness: 0.1, ..settings(40, 10) }).unwrap()[0];
        assert!(best.score < 0.25 * random, "{} against {random}", best.score);
    }
}

#[test]
fn touching_zones_get_different_colours() {
    let graph = build_graph(&grid(12), Rule::Rook, None).unwrap();
    let objective = Objective::equality_squared(&values(144, 9), 20).unwrap();
    let zoning = design(&graph, &objective, &settings(20, 1)).unwrap().remove(0).partition;
    let colours = zds_core::display::zone_colours(&graph, zoning.zone_of(), 20, 8);
    for (a, b, _) in graph.edges() {
        let (a, b) = (zoning.zone_of()[a as usize] as usize, zoning.zone_of()[b as usize] as usize);
        assert!(a == b || colours[a] != colours[b]);
    }
}

#[test]
fn a_cancelled_search_stops() {
    let graph = build_graph(&grid(4), Rule::Rook, None).unwrap();
    let objective = Objective::equality_absolute(&values(16, 1), 3).unwrap();
    let control = zds_core::Control::default();
    zds_core::design_with(&graph, &objective, &settings(3, 6), &control).unwrap();
    assert_eq!(control.finished(), 6);
    control.cancel();
    let stopped = zds_core::design_with(&graph, &objective, &settings(3, 6), &control);
    assert!(matches!(stopped, Err(zds_core::Error::Cancelled)));
}

#[test]
fn annealing_gives_better_whole_zones() {
    const SIDE: u32 = 30;
    let edges = (0..SIDE * SIDE).flat_map(|u| {
        let right = (u % SIDE + 1 < SIDE).then_some((u, u + 1, 1.0));
        let below = (u + SIDE < SIDE * SIDE).then_some((u, u + SIDE, 1.0));
        right.into_iter().chain(below)
    });
    let graph = Graph::from_edges((SIDE * SIDE) as usize, edges.collect::<Vec<_>>());
    let noise: Vec<f64> = (0..SIDE * SIDE).map(|u| f64::from(u * 7919 % 101)).collect();
    let similar = Objective::homogeneity(std::slice::from_ref(&noise)).unwrap();
    let equal = Objective::equality_squared(&noise, 20).unwrap();
    let mixed = Objective::weighted(vec![(similar.clone(), 1.0), (equal.clone(), 1.0)]).unwrap();
    for objective in [similar, equal, mixed] {
        let with = |annealing| design(&graph, &objective, &Settings { compactness: 0.1, annealing, ..settings(20, 20) }).unwrap();
        let (plain, annealed) = (with(false), with(true));
        assert_eq!(annealed.len(), 20);
        for o in &annealed {
            o.partition.check(&graph).unwrap();
            assert_eq!(o.partition.zones(), 20);
        }
        assert!(annealed[0].combined < plain[0].combined, "{} {}", annealed[0].combined, plain[0].combined);
        let again = with(true);
        assert!(annealed.iter().zip(&again).all(|(a, b)| a.partition.zone_of() == b.partition.zone_of()));
    }
}

#[test]
fn exact_groups_improve_small_zones_and_repeat() {
    const SIDE: u32 = 30;
    let edges = (0..SIDE * SIDE).flat_map(|u| {
        let right = (u % SIDE + 1 < SIDE).then_some((u, u + 1, 1.0));
        let below = (u + SIDE < SIDE * SIDE).then_some((u, u + SIDE, 1.0));
        right.into_iter().chain(below)
    });
    let graph = Graph::from_edges((SIDE * SIDE) as usize, edges.collect::<Vec<_>>());
    let noise: Vec<f64> = (0..SIDE * SIDE).map(|u| f64::from(u * 7919 % 101)).collect();
    let similar = Objective::homogeneity(std::slice::from_ref(&noise)).unwrap();
    let equal = Objective::equality_absolute(&noise, 150).unwrap();
    for objective in [similar, equal] {
        for annealing in [false, true] {
            let with = |exact_groups| {
                let settings = Settings { compactness: 0.1, annealing, exact_groups, fewest: 3, ..settings(150, 20) };
                design(&graph, &objective, &settings).unwrap()
            };
            let (plain, exact) = (with(false), with(true));
            assert_eq!(exact.len(), 20);
            for o in &exact {
                o.partition.check(&graph).unwrap();
                assert_eq!(o.partition.zones(), 150);
                assert!(o.partition.sizes().iter().all(|&s| s >= 3));
                let before = plain.iter().find(|p| p.run == o.run).unwrap();
                assert!(o.combined <= before.combined);
            }
            assert!(exact[0].combined < plain[0].combined, "{} {}", exact[0].combined, plain[0].combined);
            assert!(exact.iter().zip(&with(true)).all(|(a, b)| a.partition.zone_of() == b.partition.zone_of()));
        }
    }
}
