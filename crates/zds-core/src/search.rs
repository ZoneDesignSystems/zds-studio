//! Local search in the spirit of Openshaw's Automated Zoning Procedure: start
//! from random contiguous zones, then move border units between zones while that
//! improves the objective. Independent runs execute in parallel.

use crate::{
    error::{Error, input},
    gpu::{Batches, Start, Table, with_batches},
    exact::improve_groups,
    minimum,
    graph::Graph,
    objective::Objective,
    partition::{LeaveTest, Partition},
};
use rand::{Rng, RngExt, SeedableRng, seq::SliceRandom};
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone)]
pub struct Settings {
    pub zones: usize,
    pub runs: usize,
    pub seed: u64,
    /// Weight on short zone borders relative to the objective; 0 ignores shape.
    /// Both are measured against typical random zonings, so 1 weighs a 10% cut
    /// in border length the same as a 10% cut in the objective.
    pub compactness: f64,
    /// Upper limit on passes over the map within one run.
    pub max_sweeps: usize,
    /// Search on a graphics card. Only for one goal, of similar values or
    /// Poisson rates. Zones differ from the CPU's but are as valid.
    pub gpu: bool,
    /// Improve the best starts further by simulated annealing.
    pub annealing: bool,
    /// Improve the best starts further by solving small groups of neighbouring
    /// zones exactly.
    pub exact_groups: bool,
    /// Fewest units in a zone; 1 sets no limit.
    pub fewest: usize,
    /// Weigh several goals by how much each can gain, and not by what random
    /// zonings score alone. Makes no difference with one goal.
    pub balance: bool,
}

/// Annealing one start takes about as long as this many plain starts.
const ANNEALING_WORK: usize = 10;
const EXACT_WORK: usize = 5;

impl Settings {
    /// Starts that are improved further: the best fifth, but not more than 32,
    /// since it pays more to have a few annealed than many.
    fn promising(&self) -> usize {
        if self.annealing || self.exact_groups { self.runs.div_ceil(5).min(32) } else { 0 }
    }

    /// Steps that [`Control`] counts for improving one start further.
    fn further_work(&self) -> usize {
        ANNEALING_WORK * usize::from(self.annealing) + EXACT_WORK * usize::from(self.exact_groups)
    }

    /// Steps that [`Control`] counts during one search.
    pub(crate) fn work(&self) -> usize {
        self.runs + self.promising() * self.further_work()
    }
}

/// Lets another thread follow a search and stop it.
#[derive(Debug, Default)]
pub struct Control {
    finished: AtomicUsize,
    planned: AtomicUsize,
    cancelled: AtomicBool,
    /// Which part of a job in several parts is running, and how many there are.
    part: AtomicUsize,
    parts: AtomicUsize,
    watcher: Option<fn(usize, usize)>,
}

impl Control {
    /// Tells the watcher the steps finished and expected whenever they change.
    pub fn new(watcher: Option<fn(usize, usize)>) -> Self {
        Self { watcher, ..Self::default() }
    }

    fn finish(&self, steps: usize) {
        self.finished.fetch_add(steps, Ordering::Relaxed);
        self.tell();
    }

    fn tell(&self) {
        if let Some(watcher) = self.watcher {
            watcher(self.finished(), self.planned());
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Adds to the number of steps expected.
    pub(crate) fn plan(&self, steps: usize) {
        self.planned.fetch_add(steps, Ordering::Relaxed);
        self.tell();
    }

    /// Starts one part, from 0, of a job in several that call [`Self::reach`].
    pub(crate) fn part(&self, part: usize, parts: usize) {
        self.part.store(part, Ordering::Relaxed);
        self.parts.store(parts, Ordering::Relaxed);
        self.reach(0, 1);
    }

    /// Says how far a job has come whose length was not known before.
    pub fn reach(&self, done: usize, all: usize) {
        /// Steps shown for each of several parts, whatever their real length.
        const STEPS: usize = 1000;
        let parts = self.parts.load(Ordering::Relaxed);
        let (done, all) = if parts > 1 {
            (self.part.load(Ordering::Relaxed) * STEPS + done * STEPS / all.max(1), parts * STEPS)
        } else {
            (done, all)
        };
        self.planned.store(all, Ordering::Relaxed);
        self.finished.store(done, Ordering::Relaxed);
        self.tell();
    }

    /// Steps expected so far. Grows while trying several numbers of zones.
    pub fn planned(&self) -> usize {
        self.planned.load(Ordering::Relaxed)
    }

    /// Steps finished so far. A start is one, and annealing it several more.
    pub fn finished(&self) -> usize {
        self.finished.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub partition: Partition,
    pub run: usize,
    /// Result without compactness. With one goal this is the goal's own score;
    /// with several it is the weighted average of `relative`.
    pub score: f64,
    /// Own score of each goal.
    pub scores: Vec<f64>,
    /// Each goal's score as a share of its average over random zonings, so 0.4
    /// means 60% better than random.
    pub relative: Vec<f64>,
    /// The least that each of several goals reached alone, as such a share.
    /// Empty with one goal, or if goals are not balanced.
    pub alone: Vec<f64>,
    /// Length of border between zones.
    pub cut: f64,
    /// What the search minimised: scaled objective plus weighted scaled border.
    pub combined: f64,
    pub moves: usize,
    /// False when `max_sweeps` stopped the run before a local optimum.
    pub converged: bool,
}

/// Runs the search `runs` times and returns every outcome, best first.
/// Results depend only on the inputs and the seed, not on thread scheduling.
pub fn design(graph: &Graph, objective: &Objective, settings: &Settings) -> Result<Vec<Outcome>, Error> {
    design_with(graph, objective, settings, &Control::default())
}

/// As [`design`], reporting progress to `control` and stopping when it says so.
pub fn design_with(
    graph: &Graph,
    objective: &Objective,
    settings: &Settings,
    control: &Control,
) -> Result<Vec<Outcome>, Error> {
    check(graph, objective, settings)?;
    if settings.gpu {
        return design_on_card(graph, objective, settings, control);
    }
    let typical = Typical::find(graph, objective, settings, control)?;
    let outcomes = (0..settings.runs)
        .into_par_iter()
        .map(|run| {
            let mut rng = ChaCha8Rng::seed_from_u64(settings.seed);
            rng.set_stream(run as u64);
            if control.is_cancelled() {
                return Err(Error::Cancelled);
            }
            // Every other run starts by merging small zones, which finds strong
            // patterns that moving one unit at a time cannot reach.
            let start = if run % 2 == 0 {
                Partition::random(graph, settings.zones, &mut rng)?
            } else {
                merged(graph, objective, &typical, settings.zones, &mut rng)?
            };
            let start = minimum::repaired(graph, objective, &typical, settings.fewest, start, &mut rng)?;
            let outcome = improve(graph, objective, &typical, settings, start, run, &mut rng, control);
            control.finish(1);
            Ok(outcome)
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let outcomes = improve_best(graph, objective, &typical, settings, outcomes, control);
    if control.is_cancelled() {
        return Err(Error::Cancelled);
    }
    Ok(outcomes)
}

fn check(graph: &Graph, objective: &Objective, settings: &Settings) -> Result<(), Error> {
    if objective.units() != graph.len() {
        return input("the objective and the map have different numbers of units");
    }
    if settings.runs == 0 {
        return input("at least one run is needed");
    }
    if !(settings.compactness.is_finite() && settings.compactness >= 0.0) {
        return input("compactness must be zero or more");
    }
    minimum::check(graph, settings.zones, settings.fewest)
}

/// A search that the graphics card works on.
struct Job<'a> {
    objective: &'a Objective,
    settings: &'a Settings,
    typical: Typical,
    table: Table,
}

/// As [`design_with`], on the graphics card. It takes over the bulk of the
/// merging and moving. The CPU prepares the starts, finishes the merging, and
/// settles the most promising zonings, now with exact scores.
fn design_on_card(
    graph: &Graph,
    objective: &Objective,
    settings: &Settings,
    control: &Control,
) -> Result<Vec<Outcome>, Error> {
    let Some(table) = objective.table() else {
        return input("the graphics card can only be used with one goal, of similar values or of rates without chi-square");
    };
    let job = Job { objective, settings, typical: Typical::find(graph, objective, settings, control)?, table };
    with_batches(graph, |batches| {
        let runs: Vec<usize> = (0..settings.runs).collect();
        let mut found = Vec::with_capacity(runs.len());
        for some in runs.chunks(batches.capacity()) {
            found.extend(run_batch(graph, batches, &job, some, control)?);
        }
        let found = settle(graph, &job, found, control);
        if control.is_cancelled() { Err(Error::Cancelled) } else { Ok(found) }
    })
}

/// Searches from the starts with the given numbers.
fn run_batch(
    graph: &Graph,
    batches: &Batches,
    job: &Job,
    runs: &[usize],
    control: &Control,
) -> Result<Vec<Outcome>, Error> {
    let Job { objective, settings, typical, table } = job;
    let zones = settings.zones;
    let stopped = || control.is_cancelled();
    // The same starts as on the CPU: every other one from small zones.
    let small: Vec<Partition> = runs
        .par_iter()
        .map(|&run| {
            let mut rng = ChaCha8Rng::seed_from_u64(settings.seed);
            rng.set_stream(run as u64);
            if run % 2 == 0 { Partition::random(graph, zones, &mut rng) } else { small_zones(graph, zones, &mut rng) }
        })
        .collect::<Result<_, _>>()?;
    let starts: Vec<Start> = runs
        .iter()
        .map(|&run| Start {
            zones,
            // The last mergers matter most, so they are made one at a time.
            stop: if run % 2 == 0 { graph.len() } else { (3 * zones).max(256) },
            salt: (settings.seed as u32).wrapping_mul(0x9E37_79B9) ^ run as u32,
            goal: typical.goals[0],
            border: typical.border,
        })
        .collect();
    let batch = batches.batch(table, &starts);
    let load = |zonings: &[Partition]| batch.load(table, zonings.iter().map(|p| (p.zone_of(), p.zones())));
    load(&small);
    batch.merge(stopped);
    let merged = batch.zone_of();
    let begun: Vec<Partition> = (runs, small, merged.par_chunks(graph.len()))
        .into_par_iter()
        .map(|(&run, small, merged)| {
            if run % 2 == 0 {
                return Ok(small);
            }
            // Should too many have merged, the CPU does it all from the start.
            let merged = Some(relabelled(graph, merged)?).filter(|m| m.zones() >= zones).unwrap_or(small);
            merge_down(graph, objective, typical, zones, merged)
        })
        .collect::<Result<_, Error>>()?;
    if control.is_cancelled() {
        return Err(Error::Cancelled);
    }
    load(&begun);
    let settled = batch.improve(settings.max_sweeps, stopped);
    let moved = batch.zone_of();
    let outcomes = (runs, settled, moved.par_chunks(graph.len())).into_par_iter().map(|(&run, settled, zone_of)| {
        // Checks again that every zone is whole.
        let partition = Partition::new(graph, zone_of.to_vec(), zones)?;
        // The card does not count units, so its moves may leave zones too small.
        let mut rng = ChaCha8Rng::seed_from_u64(settings.seed ^ 0xF1);
        rng.set_stream(run as u64);
        let partition = minimum::repaired(graph, objective, typical, settings.fewest, partition, &mut rng)?;
        control.finish(1);
        Ok(typical.outcome(graph, objective, partition, run, 0, settled))
    });
    outcomes.collect()
}

/// Gives the zones numbers without gaps.
fn relabelled(graph: &Graph, zone_of: &[u32]) -> Result<Partition, Error> {
    let mut labels = vec![u32::MAX; zone_of.len()];
    let mut used = 0;
    let zone_of = zone_of.iter().map(|&z| {
        let label = &mut labels[z as usize];
        if *label == u32::MAX {
            *label = used;
            used += 1;
        }
        *label
    });
    let zone_of = zone_of.collect();
    Partition::new(graph, zone_of, used as usize)
}

/// Lets the CPU improve the most promising eighth of the outcomes as far as it
/// can, then puts all in order.
fn settle(graph: &Graph, job: &Job, mut found: Vec<Outcome>, control: &Control) -> Vec<Outcome> {
    found.sort_by(best_first);
    let promising = found.len().div_ceil(8).max(4).min(found.len());
    found[..promising].par_iter_mut().for_each(|outcome| {
        let mut rng = ChaCha8Rng::seed_from_u64(job.settings.seed ^ 0x5EED);
        rng.set_stream(outcome.run as u64);
        let start = outcome.partition.clone();
        *outcome = improve(graph, job.objective, &job.typical, job.settings, start, outcome.run, &mut rng, control);
    });
    improve_best(graph, job.objective, &job.typical, job.settings, found, control)
}

fn best_first(a: &Outcome, b: &Outcome) -> std::cmp::Ordering {
    a.combined.total_cmp(&b.combined).then(a.run.cmp(&b.run))
}

/// Puts the outcomes in order, after improving the best further if that is wanted.
fn improve_best(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    settings: &Settings,
    mut found: Vec<Outcome>,
    control: &Control,
) -> Vec<Outcome> {
    found.sort_by(best_first);
    found[..settings.promising()].par_iter_mut().for_each(|outcome| {
        let mut rng = ChaCha8Rng::seed_from_u64(settings.seed ^ 0xA22EA1);
        rng.set_stream(outcome.run as u64);
        if settings.annealing {
            let mut partition = outcome.partition.clone();
            let moves = anneal(graph, objective, typical, settings.fewest, &mut partition, &mut rng, control);
            let mut new = improve(graph, objective, typical, settings, partition, outcome.run, &mut rng, control);
            new.moves += outcome.moves + moves;
            if new.combined < outcome.combined {
                *outcome = new;
            }
        }
        if settings.exact_groups {
            let mut partition = outcome.partition.clone();
            if improve_groups(graph, objective, typical, settings.fewest, &mut partition, control) > 0 {
                // New borders may open moves between a group and zones outside it.
                let mut new = improve(graph, objective, typical, settings, partition, outcome.run, &mut rng, control);
                new.moves += outcome.moves;
                if new.combined < outcome.combined {
                    *outcome = new;
                }
            }
        }
        control.finish(settings.further_work());
    });
    found.sort_by(best_first);
    found
}

/// Simulated annealing. Moves that make things worse are also accepted, by
/// chance, and less and less often as it cools. That leads out of zonings that
/// no single move can improve. Returns the number of moves made.
fn anneal(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    fewest: usize,
    partition: &mut Partition,
    rng: &mut impl Rng,
    control: &Control,
) -> usize {
    // Small maps are quick, so they get more passes.
    let sweeps = (2_000_000 / graph.len()).clamp(200, 1000);
    // The temperature starts at this share of the median size of a change, and
    // falls to a hundredth of that. Found by trial on maps of 395 to 33,755
    // areas. The mean is no guide, since a few extreme areas can rule it.
    const HEAT: f64 = 0.3;
    const COOLED: f64 = 0.01;
    let width = objective.width();
    let nothing = vec![0.0; width];
    let goals = typical.goals.as_slice();
    let mut sums = partition.sums(objective);
    let mut test = LeaveTest::new(graph.len());
    let mut order: Vec<u32> = (0..graph.len() as u32).collect();
    let mut around: Vec<Near> = Vec::new();
    let mut sizes: Vec<f64> = Vec::new();
    let (mut median, mut moves) = (0.0, 0);
    // The first pass moves nothing and only measures the size of changes.
    for sweep in 0..=sweeps {
        if control.is_cancelled() {
            break;
        }
        let temperature = HEAT * median * COOLED.powf(sweep as f64 / sweeps as f64);
        order.shuffle(rng);
        for &unit in &order {
            let from = partition.zone_of()[unit as usize];
            if partition.sizes()[from as usize] as usize <= fewest {
                continue;
            }
            let own_border = borders_around(graph, partition, typical, unit, &mut around);
            if around.is_empty() {
                continue;
            }
            let near = around[rng.random_range(0..around.len())];
            let to = near.zone;
            let own = objective.unit(unit);
            let [donor, taker] = [from, to].map(|z| &sums[z as usize * width..][..width]);
            let change = objective.zone(donor, own, -1.0, goals) - objective.zone(donor, &nothing, 1.0, goals)
                + objective.zone(taker, own, 1.0, goals)
                - objective.zone(taker, &nothing, 1.0, goals)
                + own_border.less(&near, typical);
            if sweep == 0 {
                sizes.push(change.abs());
            } else if (change < 0.0 || rng.random::<f64>() < (-change / temperature).exp())
                && test.can_leave(graph, partition, unit)
            {
                for (i, v) in own.iter().enumerate() {
                    sums[from as usize * width + i] -= v;
                    sums[to as usize * width + i] += v;
                }
                partition.move_unit(unit, to);
                moves += 1;
            }
        }
        if sweep == 0 && !sizes.is_empty() {
            let middle = sizes.len() / 2;
            median = *sizes.select_nth_unstable_by(middle, f64::total_cmp).1;
        }
        // Clear rounding error accumulated by the running sums.
        sums = partition.sums(objective);
    }
    moves
}

/// What holds a unit to a zone: the border they share, and the moves between
/// them, which are weighted already.
#[derive(Clone, Copy)]
pub(crate) struct Near {
    pub zone: u32,
    border: f64,
    tie: f64,
}

impl Near {
    /// The cost of leaving this zone for the other.
    pub fn less(&self, other: &Self, typical: &Typical) -> f64 {
        (self.border - other.border) * typical.border + (self.tie - other.tie)
    }
}

/// Lists the zones next to a unit with what holds it to each, and returns the
/// same for its own zone.
pub(crate) fn borders_around(graph: &Graph, partition: &Partition, typical: &Typical, unit: u32, around: &mut Vec<Near>) -> Near {
    let from = partition.zone_of()[unit as usize];
    let mut own = Near { zone: from, border: 0.0, tie: 0.0 };
    around.clear();
    for (n, border) in graph.borders(unit) {
        let z = partition.zone_of()[n as usize];
        if z == from {
            own.border += border;
        } else if let Some(entry) = around.iter_mut().find(|e| e.zone == z) {
            entry.border += border;
        } else {
            around.push(Near { zone: z, border, tie: 0.0 });
        }
    }
    if let Some(ties) = typical.ties.as_ref().filter(|_| !around.is_empty()) {
        for (n, tie) in ties.borders(unit) {
            let z = partition.zone_of()[n as usize];
            if z == from {
                own.tie += tie;
            } else if let Some(entry) = around.iter_mut().find(|e| e.zone == z) {
                entry.tie += tie;
            }
        }
    }
    own
}

/// What random zonings score on average. Dividing by these puts goals measured
/// in different units, and the border length, on one scale.
pub(crate) struct Typical {
    pub scores: Vec<f64>,
    /// Share of each goal in the score. If balanced, goals that can gain little
    /// over random zonings get more than the user gave them, so that equal
    /// weights mean equal parts of what each can gain.
    pub weights: Vec<f64>,
    /// See [`Outcome::alone`].
    pub alone: Vec<f64>,
    /// Weight of each goal divided by its average.
    pub goals: Vec<f64>,
    /// Weight of the border length divided by its average.
    pub border: f64,
    /// Moves between units, weighted and added up over the goals that count them.
    pub ties: Option<Graph>,
}

impl Typical {
    /// The seed is fixed so that `combined` is comparable between searches with
    /// different seeds.
    pub fn find(graph: &Graph, objective: &Objective, settings: &Settings, control: &Control) -> Result<Self, Error> {
        const SAMPLES: usize = 10;
        let mut scores = vec![0.0; objective.weights().len()];
        let mut cut = 0.0;
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        for _ in 0..SAMPLES {
            let partition = Partition::random(graph, settings.zones, &mut rng)?;
            scores.iter_mut().zip(partition.scores(objective)).for_each(|(t, s)| *t += s / SAMPLES as f64);
            cut += partition.cut(graph) / SAMPLES as f64;
        }
        let scale = |weight: f64, average: f64| if average > 0.0 { weight / average } else { weight };
        let several = objective.weights().iter().filter(|w| **w > 0.0).count() > 1;
        let alone = if settings.balance && several { best_alone(graph, objective, settings, &scores, control)? } else { vec![] };
        let mut weights = objective.weights().to_vec();
        if !alone.is_empty() {
            // A goal that hardly responds to the zones must not rule them.
            weights.iter_mut().zip(&alone).for_each(|(w, a)| *w /= (1.0 - a).max(0.02));
            let total: f64 = weights.iter().sum();
            weights.iter_mut().for_each(|w| *w /= total);
        }
        let goals: Vec<f64> = weights.iter().zip(&scores).map(|(&w, &s)| scale(w, s)).collect();
        let ties = Self::ties(objective, &goals);
        Ok(Self { scores, weights, alone, goals, border: scale(settings.compactness, cut), ties })
    }

    pub fn ties(objective: &Objective, goals: &[f64]) -> Option<Graph> {
        let weighted = objective.ties().iter().flat_map(|(part, ties)| ties.edges().map(|(a, b, v)| (a, b, v * goals[*part])));
        (!objective.ties().is_empty()).then(|| Graph::from_edges(objective.units(), weighted))
    }

    /// The score without compactness, and what the search minimises.
    pub fn totals(&self, scores: &[f64], cut: f64) -> (f64, f64) {
        let relative = |(s, t): (&f64, &f64)| if *t > 0.0 { s / t } else { 0.0 };
        let score = match scores {
            [only] => *only,
            _ => scores.iter().zip(&self.scores).map(relative).zip(&self.weights).map(|(r, w)| r * w).sum(),
        };
        (score, scores.iter().zip(&self.goals).map(|(s, g)| s * g).sum::<f64>() + cut * self.border)
    }

    /// Works out every score of a finished zoning.
    pub fn outcome(&self, graph: &Graph, objective: &Objective, partition: Partition, run: usize, moves: usize, converged: bool) -> Outcome {
        let (scores, cut) = (partition.scores(objective), partition.cut(graph));
        let relative: Vec<f64> =
            scores.iter().zip(&self.scores).map(|(s, t)| if *t > 0.0 { s / t } else { 0.0 }).collect();
        let (score, combined) = self.totals(&scores, cut);
        Outcome { partition, run, score, scores, relative, alone: self.alone.clone(), cut, combined, moves, converged }
    }
}

/// The least that a short search finds for each goal by itself, annealed if the
/// design is, since a weak one would flatter the design. As a share of
/// its average over random zonings. The seed is fixed, as for that average.
fn best_alone(graph: &Graph, objective: &Objective, settings: &Settings, random: &[f64], control: &Control) -> Result<Vec<f64>, Error> {
    const STARTS: usize = 16;
    let settings = Settings { runs: STARTS, seed: 0, compactness: 0.0, gpu: false, exact_groups: false, balance: false, ..settings.clone() };
    let part = |(part, random): (usize, &f64)| {
        if objective.weights()[part] == 0.0 || *random <= 0.0 {
            return Ok(0.0);
        }
        control.plan(settings.work());
        Ok(design_with(graph, &objective.only(part), &settings, control)?[0].scores[0] / random)
    };
    random.iter().enumerate().map(part).collect()
}

/// The cheapest merger open to one zone. The versions show whether either zone
/// has changed since the cost was worked out.
#[derive(PartialEq)]
struct Merger {
    cost: f64,
    zones: (u32, u32),
    versions: (u32, u32),
    /// Which of the two zones this is the cheapest merger for.
    owner: u32,
}

impl Eq for Merger {}

impl Ord for Merger {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Cheapest first in a heap that gives the greatest first.
        other.cost.total_cmp(&self.cost).then(other.zones.cmp(&self.zones)).then(other.versions.cmp(&self.versions))
    }
}

impl PartialOrd for Merger {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Grows a random number of small zones, then merges the neighbours that cost
/// least until `zones` are left.
fn merged(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    zones: usize,
    rng: &mut impl Rng,
) -> Result<Partition, Error> {
    merge_down(graph, objective, typical, zones, small_zones(graph, zones, rng)?)
}

fn small_zones(graph: &Graph, zones: usize, rng: &mut impl Rng) -> Result<Partition, Error> {
    let most = graph.len() as f64;
    let few = (2.0 * zones as f64).min(most);
    let small = (few * (most / few).powf(rng.random::<f64>())).round() as usize;
    Partition::random(graph, small, rng)
}

/// Moves between zones that merge, added up from their units.
struct Tied<'a> {
    ties: &'a Graph,
    zone_of: Vec<u32>,
    members: Vec<Vec<u32>>,
}

impl<'a> Tied<'a> {
    fn new(ties: &'a Graph, start: &Partition) -> Self {
        let mut members = vec![Vec::new(); start.zones()];
        (0..).zip(start.zone_of()).for_each(|(u, &z)| members[z as usize].push(u));
        Self { ties, zone_of: start.zone_of().to_vec(), members }
    }

    fn between(&self, a: u32, b: u32) -> f64 {
        let (few, other) = if self.members[a as usize].len() <= self.members[b as usize].len() { (a, b) } else { (b, a) };
        let units = self.members[few as usize].iter();
        units.flat_map(|&u| self.ties.borders(u)).filter(|(n, _)| self.zone_of[*n as usize] == other).map(|(_, tie)| tie).sum()
    }

    fn join(&mut self, a: u32, b: u32) {
        let units = std::mem::take(&mut self.members[b as usize]);
        units.iter().for_each(|&u| self.zone_of[u as usize] = a);
        self.members[a as usize].extend(units);
    }
}

/// Merges the neighbours that cost least until `zones` are left.
pub(crate) fn merge_down(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    zones: usize,
    start: Partition,
) -> Result<Partition, Error> {
    let small = start.zones();
    let width = objective.width();
    let nothing = vec![0.0; width];
    let mut sums = start.sums(objective);
    // Border and moves between each zone and those next to it.
    let mut borders: Vec<BTreeMap<u32, (f64, f64)>> = vec![BTreeMap::new(); small];
    for (a, b, border) in graph.edges() {
        let (a, b) = (start.zone_of()[a as usize], start.zone_of()[b as usize]);
        if a != b {
            borders[a as usize].entry(b).or_default().0 += border;
            borders[b as usize].entry(a).or_default().0 += border;
        }
    }
    // Zones that are not next to each other may be later, when others have
    // merged. Their moves are then added up from the units.
    let mut tied = typical.ties.as_ref().map(|ties| Tied::new(ties, &start));
    for (a, b, tie) in typical.ties.iter().flat_map(Graph::edges) {
        let (a, b) = (start.zone_of()[a as usize], start.zone_of()[b as usize]);
        if let Some(entry) = borders[a as usize].get_mut(&b) {
            entry.1 += tie;
            borders[b as usize].get_mut(&a).expect("both ways").1 += tie;
        }
    }
    let mut versions = vec![0u32; small];
    // Step at which each zone last changed. It settles the order in which costs
    // are added up, so that rounding, and so the choice, is always the same.
    let mut changed = vec![0usize; small];
    let mut into: Vec<u32> = (0..small as u32).collect();
    let single = |sums: &[f64], a: u32| objective.zone(&sums[a as usize * width..][..width], &nothing, 1.0, &typical.goals);
    let mut own: Vec<f64> = (0..small as u32).map(|a| single(&sums, a)).collect();
    // Keeping one merger for each zone, and not every possible one, matters when
    // a zone with thousands of neighbours changes at each step. None is missed:
    // whichever zone of a pair changed last has a merger at least as cheap.
    let cheapest = |sums: &[f64], own: &[f64], versions: &[u32], changed: &[usize], around: &BTreeMap<u32, (f64, f64)>, owner: u32| {
        let options = around.iter().map(|(&z, &(border, tie))| {
            let later = (changed[owner as usize], z) > (changed[z as usize], owner);
            let (a, b) = if later { (owner, z) } else { (z, owner) };
            let (x, y) = (&sums[a as usize * width..][..width], &sums[b as usize * width..][..width]);
            Merger {
                cost: objective.zone(x, y, 1.0, &typical.goals) - own[a as usize] - own[b as usize] - border * typical.border - tie,
                zones: (a, b),
                versions: (versions[a as usize], versions[b as usize]),
                owner,
            }
        });
        // The heap gives the greatest first, which is the cheapest.
        options.max()
    };
    let mut heap: BinaryHeap<Merger> = (0..small as u32)
        .filter_map(|a| cheapest(&sums, &own, &versions, &changed, &borders[a as usize], a))
        .collect();
    let (mut left, mut step) = (small, 0);
    while left > zones {
        // Zones cannot run out of neighbours first: the number of zones was
        // checked against the number of separate pieces.
        let next = heap.pop().expect("neighbouring zones to merge");
        let (mut a, mut b) = next.zones;
        let current = (versions[a as usize], versions[b as usize]);
        if next.versions != current {
            let (then, now) = if next.owner == a { (next.versions.0, current.0) } else { (next.versions.1, current.1) };
            // Its partner changed but the zone itself did not: look again.
            if then == now {
                heap.extend(cheapest(&sums, &own, &versions, &changed, &borders[next.owner as usize], next.owner));
            }
            continue;
        }
        if borders[a as usize].len() < borders[b as usize].len() {
            (a, b) = (b, a);
        }
        for i in 0..width {
            sums[a as usize * width + i] += sums[b as usize * width + i];
        }
        own[a as usize] = single(&sums, a);
        into[b as usize] = a;
        versions[a as usize] += 1;
        versions[b as usize] += 1;
        step += 1;
        changed[a as usize] = step;
        let gone = std::mem::take(&mut borders[b as usize]);
        if let Some(tied) = &mut tied {
            let own = std::mem::take(&mut borders[a as usize]);
            let mut together: BTreeMap<u32, (f64, f64)> = own.iter().filter(|(z, _)| **z != b).map(|(&z, &pair)| (z, pair)).collect();
            for (&z, &(border, tie)) in gone.iter().filter(|(z, _)| **z != a) {
                let entry = together.entry(z).or_insert_with(|| (0.0, tied.between(a, z)));
                entry.0 += border;
                entry.1 += tie;
            }
            for (&z, entry) in together.iter_mut().filter(|(z, _)| !gone.contains_key(z)) {
                entry.1 += tied.between(b, z);
            }
            for (&z, &pair) in &together {
                borders[z as usize].remove(&b);
                borders[z as usize].insert(a, pair);
            }
            borders[a as usize] = together;
            tied.join(a, b);
        } else {
            for (z, (border, _)) in gone {
                borders[z as usize].remove(&b);
                if z != a {
                    borders[a as usize].entry(z).or_default().0 += border;
                    borders[z as usize].entry(a).or_default().0 += border;
                }
            }
        }
        heap.extend(cheapest(&sums, &own, &versions, &changed, &borders[a as usize], a));
        left -= 1;
    }
    let mut labels = vec![u32::MAX; small];
    let mut used = 0;
    let zone_of = start.zone_of().iter().map(|&z| {
        let mut z = z as usize;
        while into[z] as usize != z {
            into[z] = into[into[z] as usize];
            z = into[z] as usize;
        }
        if labels[z] == u32::MAX {
            labels[z] = used;
            used += 1;
        }
        labels[z]
    });
    let zone_of = zone_of.collect();
    Partition::new(graph, zone_of, zones)
}

#[allow(clippy::too_many_arguments)]
fn improve(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    settings: &Settings,
    mut partition: Partition,
    run: usize,
    rng: &mut impl Rng,
    control: &Control,
) -> Outcome {
    let width = objective.width();
    let nothing = vec![0.0; width];
    let goals = typical.goals.as_slice();

    let mut sums = partition.sums(objective);
    let mut test = LeaveTest::new(graph.len());
    let mut order: Vec<u32> = (0..graph.len() as u32).collect();
    let (mut moves, mut converged) = (0, false);
    // Neighbouring zones of the current unit and what holds it to each.
    let mut around: Vec<Near> = Vec::new();
    // Neighbours each unit has in other zones. Most units of a large map have
    // none and cannot move, so they are passed over without a closer look.
    let mut outside: Vec<u32> = (0..graph.len() as u32)
        .map(|u| {
            let zone_of = partition.zone_of();
            graph.neighbours(u).iter().filter(|&&n| zone_of[n as usize] != zone_of[u as usize]).count() as u32
        })
        .collect();

    for _ in 0..settings.max_sweeps {
        if control.is_cancelled() {
            break;
        }
        order.shuffle(rng);
        let before = moves;
        for &unit in &order {
            if outside[unit as usize] == 0 {
                continue;
            }
            let from = partition.zone_of()[unit as usize];
            let own_border = borders_around(graph, &partition, typical, unit, &mut around);
            if partition.sizes()[from as usize] as usize <= settings.fewest {
                continue;
            }
            let own = objective.unit(unit);
            let donor = &sums[from as usize * width..][..width];
            let donor_change = objective.zone(donor, own, -1.0, goals) - objective.zone(donor, &nothing, 1.0, goals);
            let best = around
                .iter()
                .map(|near| {
                    let z = near.zone;
                    let taker = &sums[z as usize * width..][..width];
                    let change = donor_change + objective.zone(taker, own, 1.0, goals)
                        - objective.zone(taker, &nothing, 1.0, goals);
                    (change + own_border.less(near, typical), z)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("a neighbouring zone");
            // Scaled scores are around 1; this ignores rounding noise, which
            // could otherwise cycle forever.
            if best.0 < -1e-12 && test.can_leave(graph, &partition, unit) {
                for (i, v) in own.iter().enumerate() {
                    sums[from as usize * width + i] -= v;
                    sums[best.1 as usize * width + i] += v;
                }
                partition.move_unit(unit, best.1);
                let mut others = 0;
                for &n in graph.neighbours(unit) {
                    let z = partition.zone_of()[n as usize];
                    if z == from {
                        outside[n as usize] += 1;
                    } else if z == best.1 {
                        outside[n as usize] -= 1;
                    }
                    others += u32::from(z != best.1);
                }
                outside[unit as usize] = others;
                moves += 1;
            }
        }
        // Clear rounding error accumulated by the running sums.
        sums = partition.sums(objective);
        if moves == before {
            converged = true;
            break;
        }
    }
    typical.outcome(graph, objective, partition, run, moves, converged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_always_takes_the_cheapest_pair() {
        const SIDE: u32 = 6;
        let edges = (0..SIDE * SIDE).flat_map(|u| {
            let right = (u % SIDE + 1 < SIDE).then_some((u, u + 1, 1.0 + f64::from(u % 5)));
            right.into_iter().chain((u + SIDE < SIDE * SIDE).then_some((u, u + SIDE, 2.0)))
        });
        let graph = Graph::from_edges(36, edges.collect::<Vec<_>>());
        for seed in 0..10 {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            let flows: Vec<_> = (0..500).map(|_| (rng.random_range(0..36), rng.random_range(0..36), rng.random::<f64>())).collect();
            let size: Vec<f64> = (0..36).map(|_| rng.random()).collect();
            let goals = vec![(Objective::moves(36, &flows, seed % 2 == 0).unwrap(), 2.0), (Objective::equality_squared(&size, 4).unwrap(), 1.0)];
            let objective = Objective::weighted(goals).unwrap();
            let settings = Settings { zones: 4, runs: 1, seed, compactness: 0.1, max_sweeps: 10, gpu: false, annealing: false, exact_groups: false, fewest: 1, balance: true };
            let typical = Typical::find(&graph, &objective, &settings, &Control::default()).unwrap();
            let start = Partition::random(&graph, 30, &mut rng).unwrap();
            let found = merge_down(&graph, &objective, &typical, 4, start.clone()).unwrap();
            // The same, with every merger tried and scored from scratch.
            let total = |p: &Partition| typical.totals(&p.scores(&objective), p.cut(&graph)).1;
            let mut slow = start;
            while slow.zones() > 4 {
                let mut best: Option<(f64, Partition)> = None;
                for a in 0..slow.zones() as u32 {
                    for b in a + 1..slow.zones() as u32 {
                        let label = |&z: &u32| if z == b { a } else if z > b { z - 1 } else { z };
                        let labels = slow.zone_of().iter().map(label).collect();
                        if let Ok(p) = Partition::new(&graph, labels, slow.zones() - 1)
                            && best.as_ref().is_none_or(|b| total(&p) < b.0)
                        {
                            best = Some((total(&p), p));
                        }
                    }
                }
                slow = best.unwrap().1;
            }
            let same = |p: &Partition| relabelled(&graph, p.zone_of()).unwrap().zone_of().to_vec();
            assert_eq!(same(&found), same(&slow), "seed {seed}");
        }
    }
}
