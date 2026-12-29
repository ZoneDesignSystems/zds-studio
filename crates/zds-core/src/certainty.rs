//! How certain each border is: in what share of the good zonings do two
//! neighbouring areas lie in different zones? Good means that the combined score
//! is at most some percent worse than the best.

use crate::{
    error::Error,
    graph::Graph,
    objective::Objective,
    partition::{LeaveTest, Partition},
    search::{Control, Typical, borders_around},
};
use rand::{Rng, RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use std::collections::HashMap;

/// Good can mean up to this many percent worse than the best.
pub const MOST_PERCENT: usize = 20;

/// Counts of zonings, and of those that separate each pair of neighbours, by
/// whole percents that the score is worse than the best.
#[derive(Debug, Clone, PartialEq)]
pub struct Certainty {
    pub zonings: Vec<u64>,
    /// One list for each percent, in the order of [`Graph::edges`].
    pub separated: Vec<Vec<u64>>,
}

impl Certainty {
    pub fn new(edges: usize) -> Self {
        Self { zonings: vec![0; MOST_PERCENT], separated: vec![vec![0; edges]; MOST_PERCENT] }
    }

    /// Place in the lists for a score, if it is good enough to be counted.
    pub(crate) fn place(score: f64, best: f64) -> Option<usize> {
        // Rounding must not move a score past a whole percent.
        let percent = if best > 0.0 { 100.0 * (score - best) / best - 1e-7 } else if score <= best { 0.0 } else { return None };
        (percent <= MOST_PERCENT as f64).then(|| (percent.ceil().max(1.0) as usize) - 1)
    }

    pub(crate) fn join(&mut self, other: &Self) {
        self.zonings.iter_mut().zip(&other.zonings).for_each(|(a, b)| *a += b);
        self.separated.iter_mut().flatten().zip(other.separated.iter().flatten()).for_each(|(a, b)| *a += b);
    }

    /// The number of zonings at most this many percent worse than the best, and
    /// the share of them that separates each pair of neighbours.
    pub fn within(&self, percent: usize) -> (u64, Vec<f64>) {
        let zonings: u64 = self.zonings[..percent].iter().sum();
        let edges = self.separated[0].len();
        let share = |e: usize| self.separated[..percent].iter().map(|s| s[e]).sum::<u64>() as f64 / zonings.max(1) as f64;
        (zonings, (0..edges).map(share).collect())
    }
}

/// What a walk needs to know about the design.
pub(crate) struct Ground<'a> {
    pub graph: &'a Graph,
    pub objective: &'a Objective,
    pub typical: &'a Typical,
    pub fewest: usize,
}

impl Ground<'_> {
    fn score(&self, partition: &Partition) -> f64 {
        self.typical.totals(&partition.scores(self.objective), partition.cut(self.graph)).1
    }

    /// Numbers of the edges around each unit, in the order of its neighbours.
    fn edges_of(&self) -> Vec<Vec<usize>> {
        let number: HashMap<(u32, u32), usize> = self.graph.edges().enumerate().map(|(e, (a, b, _))| ((a, b), e)).collect();
        let around = |u: u32| self.graph.neighbours(u).iter().map(|&n| number[&(n.min(u), n.max(u))]).collect();
        (0..self.graph.len() as u32).map(around).collect()
    }
}

/// How the walks go about it.
struct Pace {
    /// The worst score that counts as good.
    limit: f64,
    slack: f64,
    steps: u64,
    seed: u64,
}

/// Steps at which one walk was at a good zoning, and at which these separated
/// each pair of neighbours.
struct Walked {
    good: u64,
    separated: Vec<u64>,
}

/// Walks at random from one zoning to another, moving one area at a time. All
/// zonings no worse than the limit are visited equally often in the long run, as
/// far as the walk can reach them. Worse ones are visited too, but the less
/// often the worse they are: at `slack` beyond the limit, 1/e times as often.
/// They do not count, and only serve as ways from some good zonings to others.
fn walk(ground: &Ground, edges_of: &[Vec<usize>], start: &Partition, pace: &Pace, rng: &mut impl Rng, control: &Control) -> Walked {
    let Ground { graph, objective, typical, fewest } = *ground;
    let Pace { limit, slack, steps, .. } = *pace;
    let width = objective.width();
    let nothing = vec![0.0; width];
    let goals = typical.goals.as_slice();
    let mut partition = start.clone();
    let mut sums = partition.sums(objective);
    let mut now = ground.score(&partition);
    let mut test = LeaveTest::new(graph.len());
    let mut around = Vec::new();
    let mut found = Walked { good: 0, separated: vec![0; graph.edge_count()] };
    // Number of good steps when each edge last changed; only then is it counted.
    let mut since = vec![0u64; graph.edge_count()];
    for step in 1..=steps {
        let unit = rng.random_range(0..graph.len() as u32);
        let from = partition.zone_of()[unit as usize];
        let own_border = borders_around(graph, &partition, typical, unit, &mut around);
        // As many places as neighbours, some empty, whatever zones they are in:
        // so a move and its return are equally likely to be tried.
        let place = rng.random_range(0..graph.neighbours(unit).len().max(1));
        if let Some(near) = around.get(place)
            && partition.sizes()[from as usize] as usize > fewest.max(1)
        {
            let to = near.zone;
            let own = objective.unit(unit);
            let [donor, taker] = [from, to].map(|z| &sums[z as usize * width..][..width]);
            let new = now + objective.zone(donor, own, -1.0, goals) - objective.zone(donor, &nothing, 1.0, goals)
                + objective.zone(taker, own, 1.0, goals)
                - objective.zone(taker, &nothing, 1.0, goals)
                + own_border.less(near, typical);
            let excess = (new.max(limit) - now.max(limit)) / slack;
            if (excess <= 0.0 || rng.random::<f64>() < (-excess).exp()) && test.can_leave(graph, &partition, unit) {
                for (i, v) in own.iter().enumerate() {
                    sums[from as usize * width + i] -= v;
                    sums[to as usize * width + i] += v;
                }
                for (&n, &e) in graph.neighbours(unit).iter().zip(&edges_of[unit as usize]) {
                    if partition.zone_of()[n as usize] != from {
                        found.separated[e] += found.good - since[e];
                    }
                    since[e] = found.good;
                }
                partition.move_unit(unit, to);
                now = new;
            }
        }
        found.good += u64::from(now <= limit);
        if step % 100_000 == 0 {
            if control.is_cancelled() {
                break;
            }
            // Clear rounding error accumulated by the running sums.
            sums = partition.sums(objective);
            now = ground.score(&partition);
        }
    }
    for (e, (a, b, _)) in graph.edges().enumerate() {
        if partition.zone_of()[a as usize] != partition.zone_of()[b as usize] {
            found.separated[e] += found.good - since[e];
        }
    }
    found
}

/// Shares estimated by walking, for maps with too many zonings to visit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Estimate {
    /// Share of the good zonings that separates each pair of neighbours, in the
    /// order of [`Graph::edges`].
    pub shares: Vec<f64>,
    /// Typical gap between the shares from one half of the walks and from the
    /// other, over borders that some good zoning has. Large gaps mean that the
    /// walks were too short. Small ones do not prove that nothing was missed.
    pub doubt: f64,
}

/// Walks that are run side by side.
pub(crate) const WALKS: usize = 32;
/// Share of the steps that should be at good zonings. On 36 cases of 20 to 30
/// areas with known answers, anything from 0.003 to 0.1 did about equally well.
const AT_GOOD: f64 = 0.1;

/// Estimates the shares of the zonings no worse than `limit`. The starts must be
/// different and as good as that, with the best first. `effort` makes the walks
/// so many times longer.
pub(crate) fn estimate(ground: &Ground, starts: &[Partition], limit: f64, effort: u64, seed: u64, control: &Control) -> Result<Estimate, Error> {
    let steps = effort * if ground.graph.len() <= 64 { 4_000_000 } else { 16_000_000 };
    let edges_of = ground.edges_of();
    let begin: Vec<&Partition> = (0..WALKS)
        .map(|i| {
            // Each half has starts of its own, so that it cannot agree with the
            // other only by never having got far from the same ones.
            let (half, place) = (i / (WALKS / 2), i % (WALKS / 2));
            let own = (starts.len() + 1 - half) / 2;
            if own == 0 { &starts[0] } else { &starts[2 * (place % own) + half] }
        })
        .collect();
    let walks = |slack: f64, steps: u64, seed: u64| -> Vec<Walked> {
        let pace = Pace { limit, slack, steps, seed };
        let one = |(i, start): (usize, &&Partition)| {
            let mut rng = ChaCha8Rng::seed_from_u64(pace.seed ^ 0xB0BDE5);
            rng.set_stream(i as u64);
            walk(ground, &edges_of, start, &pace, &mut rng, control)
        };
        begin.par_iter().enumerate().map(one).collect()
    };
    let good = |walked: &[Walked]| walked.iter().map(|w| w.good).sum::<u64>();
    // The more slack, the easier it is to get around, but the less time is spent
    // at good zonings. Short walks find how much slack leaves the wanted share.
    let trial = steps / effort / 20;
    let (mut low, mut high) = (limit.abs().max(1e-9) * 1e-6, limit.abs().max(1e-9));
    for _ in 0..12 {
        let middle = (low * high).sqrt();
        let share = good(&walks(middle, trial, seed.wrapping_add(1))) as f64 / (trial * WALKS as u64) as f64;
        if share > AT_GOOD { low = middle } else { high = middle }
    }
    let walked = walks(low, steps, seed);
    if control.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let shares = |some: &[Walked]| -> Vec<f64> {
        let all = good(some).max(1) as f64;
        (0..some[0].separated.len()).map(|e| some.iter().map(|w| w.separated[e]).sum::<u64>() as f64 / all).collect()
    };
    let halves = walked.split_at(WALKS / 2);
    let (a, b) = (shares(halves.0), shares(halves.1));
    let gaps: Vec<f64> = a.iter().zip(&b).filter(|(a, b)| **a + **b > 0.0).map(|(a, b)| (a - b).abs()).collect();
    let doubt = gaps.iter().sum::<f64>() / gaps.len().max(1) as f64;
    Ok(Estimate { shares: shares(&walked), doubt })
}
