//! What theory says must hold, checked on made-up maps: mostly about several
//! goals in one design.

use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use zds_core::{Graph, Objective, Outcome, Partition, Settings, Spec, design};

fn grid(wide: u32, high: u32) -> Graph {
    let edges = (0..wide * high).flat_map(|u| {
        let right = (u % wide + 1 < wide).then_some((u, u + 1, 1.0));
        right.into_iter().chain((u + wide < wide * high).then_some((u, u + wide, 1.0)))
    });
    Graph::from_edges((wide * high) as usize, edges.collect::<Vec<_>>())
}

fn values(n: usize, seed: u64) -> Vec<f64> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    (0..n).map(|_| rng.random_range(1..100) as f64).collect()
}

fn settings(zones: usize, runs: usize) -> Settings {
    Settings { zones, runs, seed: 7, compactness: 0.0, max_sweeps: 1000, gpu: false, annealing: true, exact_groups: true, fewest: 1, balance: true }
}

fn mix(goals: &[(&Objective, f64)]) -> Objective {
    Objective::weighted(goals.iter().map(|(o, w)| ((*o).clone(), *w)).collect()).unwrap()
}

/// Every zoning of a small map.
fn all(graph: &Graph, zones: usize) -> Vec<Partition> {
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
    let mut out = vec![];
    extend(&mut vec![], 0, graph, zones, &mut out);
    out
}

#[test]
fn mixed_designs_are_never_beaten_on_every_goal_and_follow_the_weights() {
    let graph = grid(4, 3);
    let every = all(&graph, 3);
    for seed in 0..6 {
        let a = Objective::equality_squared(&values(12, seed), 3).unwrap();
        let b = Objective::homogeneity(&[values(12, seed + 50)]).unwrap();
        let flows: Vec<_> = (0..12).flat_map(|i| (0..12).map(move |j| (i, j, f64::from((i * 5 + j * 7 + seed as u32) % 9)))).collect();
        let c = Objective::moves(12, &flows, true).unwrap();
        for (first, second) in [(&a, &b), (&b, &c), (&a, &c)] {
            let scored: Vec<[f64; 2]> = every.iter().map(|p| [p.score(first), p.score(second)]).collect();
            let mut before: Option<[f64; 2]> = None;
            for weight in [0.02, 0.1, 0.3, 0.5, 0.7, 0.9, 0.98] {
                let best = design(&graph, &mix(&[(first, weight), (second, 1.0 - weight)]), &settings(3, 60)).unwrap().remove(0);
                let own = [best.scores[0], best.scores[1]];
                // Pareto optimal: no zoning is better on one goal and as good on the other.
                let beaten = scored.iter().find(|s| s[0] <= own[0] + 1e-9 && s[1] <= own[1] + 1e-9 && (s[0] < own[0] - 1e-6 || s[1] < own[1] - 1e-6));
                assert!(beaten.is_none(), "seed {seed} weight {weight}: {own:?} against {beaten:?}");
                // More weight on a goal never makes it worse, nor the other better.
                if let Some(old) = before {
                    assert!(own[0] <= old[0] + 1e-9 && own[1] >= old[1] - 1e-9, "seed {seed} weight {weight}: {own:?} after {old:?}");
                }
                before = Some(own);
            }
        }
    }
}

/// Share of the gain over random zonings that a goal could have alone.
fn reached(o: &Outcome) -> Vec<f64> {
    o.relative.iter().zip(&o.alone).map(|(r, a)| (1.0 - r) / (1.0 - a)).collect()
}

#[test]
fn no_goal_is_crushed_by_one_that_can_gain_more() {
    // Moves can gain little over random zonings, and equal totals nearly all.
    let graph = grid(15, 15);
    let near = |a: u32, b: u32| f64::from((a / 15).abs_diff(b / 15) + (a % 15).abs_diff(b % 15));
    let flows: Vec<_> = (0..225).flat_map(|a| (0..225).filter(move |b| *b != a).map(move |b| (a, b, 1.0 + 60.0 / near(a, b).powi(2)))).collect();
    let (moves, equal) = (Objective::moves(225, &flows, true).unwrap(), Objective::equality_squared(&values(225, 3), 12).unwrap());
    let both = mix(&[(&moves, 1.0), (&equal, 1.0)]);
    let fair = design(&graph, &both, &settings(12, 40)).unwrap().remove(0);
    let plain = design(&graph, &both, &Settings { balance: false, ..settings(12, 40) }).unwrap().remove(0);
    // Weights say what matters, and cannot promise equal parts. But no goal is
    // crushed, and the one that can gain little gets clearly more than without.
    let parts = reached(&fair);
    let before = (1.0 - plain.relative[0]) / (1.0 - fair.alone[0]);
    assert!(parts.iter().all(|p| *p > 0.5) && parts[0] > before + 0.05, "{parts:?}, and {before} unbalanced");
    assert!(plain.alone.is_empty());
}

#[test]
fn what_should_not_matter_does_not() {
    let graph = grid(12, 12);
    let zones = |o: &Objective, balance| design(&graph, o, &Settings { balance, ..settings(9, 20) }).unwrap()[0].partition.zone_of().to_vec();
    let (size, other) = (values(144, 1), values(144, 2));
    let equal = Objective::equality_squared(&size, 9).unwrap();
    let similar = Objective::homogeneity(std::slice::from_ref(&other)).unwrap();
    let usual = zones(&mix(&[(&equal, 1.0), (&similar, 1.0)]), true);
    // The units of a field. Powers of 2, so that rounding is the same.
    let larger = Objective::equality_squared(&size.iter().map(|v| v * 1024.0).collect::<Vec<_>>(), 9).unwrap();
    assert_eq!(zones(&mix(&[(&larger, 1.0), (&similar, 1.0)]), true), usual);
    // Weights of 1 and 1, or 50 and 50.
    assert_eq!(zones(&mix(&[(&equal, 50.0), (&similar, 50.0)]), true), usual);
    // With one goal there is nothing to balance, nor with one that has no weight.
    assert_eq!(zones(&equal, true), zones(&equal, false));
    assert_eq!(zones(&mix(&[(&equal, 1.0), (&similar, 0.0)]), true), zones(&equal, true));
}

#[test]
fn looser_limits_never_give_worse_optima() {
    let graph = grid(4, 3);
    let similar = Objective::homogeneity(&[values(12, 9)]).unwrap();
    let best = |graph: &Graph, zones, fewest| design(graph, &similar, &Settings { fewest, ..settings(zones, 60) }).unwrap()[0].score;
    // More zones, smaller zones allowed, and more neighbours can only help.
    let by_zones: Vec<f64> = (1..=12).map(|z| best(&graph, z, 1)).collect();
    assert!(by_zones.windows(2).all(|w| w[1] <= w[0] + 1e-9), "{by_zones:?}");
    assert!((by_zones[0] - 12.0).abs() < 1e-9 && by_zones[11] < 1e-9, "all differences, then none: {by_zones:?}");
    let by_fewest: Vec<f64> = (1..=4).map(|f| best(&graph, 3, f)).collect();
    assert!(by_fewest.windows(2).all(|w| w[1] >= w[0] - 1e-9), "{by_fewest:?}");
    let corners = (0..12u32).flat_map(|u| [(u % 4 < 3 && u < 8).then_some((u, u + 5, 0.0)), (u % 4 > 0 && u < 8).then_some((u, u + 3, 0.0))]).flatten();
    let queen = Graph::from_edges(12, graph.edges().chain(corners));
    assert!((2..6).all(|z| best(&queen, z, 1) <= best(&graph, z, 1) + 1e-9));
}

#[test]
fn older_settings_keep_their_way_of_weighing() {
    let text = r#"{"criteria":[{"aim":"equal-totals","field":"a","squared":true,"weight":1}],"zones":3,"compactness":0,"runs":1,"seed":1,"max_sweeps":10,"contiguity":{"rule":"rook","tolerance":null,"link_islands":false}}"#;
    let spec: Spec = serde_json::from_str(text).unwrap();
    assert!(!spec.balance);
    let again: Spec = serde_json::from_str(&serde_json::to_string(&Spec { balance: true, ..spec }).unwrap()).unwrap();
    assert!(again.balance);
}
