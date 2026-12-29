//! Studies of all the zonings that a small map can have: which is best, how the
//! others score, and how much statistics depend on where the borders run. That
//! last question is the aggregation part of the modifiable areal unit problem.

use crate::{
    certainty::Certainty,
    error::{Error, input},
    exact::improve_whole,
    graph::Graph,
    layer::Layer,
    objective::Objective,
    partition::Partition,
    search::{Control, Outcome, Typical, design_with},
    spec::{Spec, similar_values},
    zonings::{MOST_UNITS, Units, Zonings},
};
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, BinaryHeap};

struct Limits {
    /// Up to this many zonings are all visited, which takes up to 3 minutes with 32 threads.
    visits: u128,
    /// Drawn at random when there are more than that.
    draws: u128,
    /// Up to this many zonings are all kept.
    keep_all: u128,
    /// Of more, this many of the best, and as many at random.
    keep: usize,
}

const LIMITS: Limits = Limits { visits: 1_000_000_000, draws: 100_000, keep_all: 100_000, keep: 1000 };
/// Zonings with the least and most of each statistic, which are always kept.
const EXTREMES: u64 = 2 * (STATISTICS.len() as u64 - 1);
/// The most zonings that one study keeps.
pub(crate) const MOST_KEPT: u64 = LIMITS.keep_all as u64 + EXTREMES;

/// At most how many zonings a study keeps when there are `count`.
pub(crate) fn most_kept(count: u128) -> u64 {
    let chosen = if count <= LIMITS.keep_all {
        count as u64
    } else if count <= LIMITS.visits {
        2 * LIMITS.keep as u64
    } else {
        1 + LIMITS.keep as u64
    };
    chosen + EXTREMES
}

/// Steps for proving the best zoning when not all are visited.
const PROOF_STEPS: u64 = 400_000_000;
/// Classes in which scores are counted, to find percentiles, and as shown.
const FINE: usize = 2000;
const BINS: usize = 40;
/// Times that all are visited: for the range of each statistic, and then to count.
const ROUNDS: usize = 2;

/// Statistics of a zoning. Those that the question does not ask for, or that
/// have no meaning for a zoning, are not numbers.
pub const STATISTICS: [&str; 14] = [
    "score", "border_length", "pearson", "spearman", "slope", "r_squared", "pearson_weighted", "slope_weighted",
    "between_share_x", "between_share_y", "intraclass_x", "intraclass_y", "size_variation", "combined",
];
const SCORE: usize = 0;
const BORDER: usize = 1;
/// The first of the six that compare X and Y.
const COMPARED: usize = 2;
const SHARE: [usize; 2] = [8, 9];
const INTRACLASS: [usize; 2] = [10, 11];
const SIZE: usize = 12;
const COMBINED: usize = 13;
pub type Statistics = [f64; STATISTICS.len()];

/// A value that zones are compared by: a field's mean over the areas in a zone,
/// or its total divided by the total of another field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub field: String,
    pub per: Option<String>,
}

impl std::fmt::Display for Variable {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.per {
            Some(per) => write!(f, "{} per {per}", self.field),
            None => write!(f, "{}", self.field),
        }
    }
}

/// What to work out for each zoning besides its score.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub x: Option<Variable>,
    /// Compared with `x`, and predicted from it by the regression.
    pub y: Option<Variable>,
    /// Field whose totals should vary little between zones, such as population.
    /// Zones also count by it in the weighted correlation and regression.
    pub size: Option<String>,
}

/// How one statistic spreads over the zonings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub statistic: String,
    /// Zonings that have a value.
    pub defined: u64,
    pub least: f64,
    pub most: f64,
    pub mean: f64,
    pub deviation: f64,
    /// Percentiles 5, 25, 50, 75 and 95, correct to a 2000th of the range.
    pub percentiles: [f64; 5],
    /// Zonings in each of equally wide classes from the least to the most.
    pub bins: Vec<u64>,
    /// The same statistic for the areas themselves, where that has a meaning.
    pub areas: Option<f64>,
}

/// Why a zoning was kept. The names are those in the project file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// One of the best, or of all when all are kept.
    Best,
    Random,
    /// Has the least or most of a statistic.
    Lowest(usize),
    Highest(usize),
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Kept::Best => write!(f, "best"),
            Kept::Random => write!(f, "random"),
            Kept::Lowest(s) => write!(f, "lowest {}", STATISTICS[*s]),
            Kept::Highest(s) => write!(f, "highest {}", STATISTICS[*s]),
        }
    }
}

#[derive(Debug, Clone)]
pub struct KeptZoning {
    pub kept: Kept,
    pub rank: usize,
    pub zone_of: Vec<u32>,
    pub statistics: Statistics,
}

/// The findings, without the zonings themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Findings {
    /// How many zonings there are, in full, or nothing if the map is too wide
    /// to count them.
    pub count: Option<String>,
    /// Zonings that the spreads are based on.
    pub studied: u64,
    /// Whether those are all there are, and not a random sample.
    pub complete: bool,
    /// Whether the best zoning is certainly the best.
    pub proven: bool,
    /// Combined score of the best, and of what the usual search found.
    pub best: f64,
    pub search: f64,
    /// Zonings better than what the usual search found, out of those studied.
    pub better_than_search: u64,
    pub spreads: Vec<Spread>,
}

pub struct Study {
    pub findings: Findings,
    /// How certain each border is, if all zonings were visited.
    pub certainty: Option<Certainty>,
    pub zonings: Vec<KeptZoning>,
}

/// For each unit, others with a higher number and what it shares with them.
type Later = Vec<Vec<(Units, f64)>>;

/// Works out all statistics of a zoning from its zones.
struct Meter<'a> {
    objective: &'a Objective,
    typical: &'a Typical,
    units: usize,
    /// Borders to units with a higher number.
    borders: Later,
    border: f64,
    /// Parts that count moves between zones, with all such moves and those of
    /// each unit with units of a higher number.
    ties: Vec<(usize, f64, Later)>,
    /// For each unit, the numbers of its edges to units with a higher number.
    edges: Vec<Vec<(usize, Units)>>,
    x: Option<Measured>,
    y: Option<Measured>,
    size: Option<Vec<f64>>,
}

/// One variable: what to add up for each area, and each area's own value.
struct Measured {
    top: Vec<f64>,
    bottom: Vec<f64>,
    /// Less their mean.
    values: Vec<f64>,
    squares: f64,
}

impl Measured {
    fn new(layer: &Layer, variable: &Variable) -> Result<Self, Error> {
        let values = similar_values(layer, &variable.field, variable.per.as_deref(), false)?;
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let values: Vec<f64> = values.iter().map(|v| v - mean).collect();
        Ok(Self {
            top: layer.numbers(&variable.field)?,
            bottom: match &variable.per {
                Some(per) => layer.numbers(per)?,
                None => vec![1.0; values.len()],
            },
            squares: values.iter().map(|v| v * v).sum(),
            values,
        })
    }

    fn zone(&self, zone: Units) -> f64 {
        let (top, bottom) = each(zone).fold((0.0, 0.0), |t, u| (t.0 + self.top[u], t.1 + self.bottom[u]));
        top / bottom
    }

    /// Share of the areas' variance that lies between zones, and the intraclass
    /// correlation, estimated from the analysis of variance.
    fn between(&self, zones: &[Units]) -> (f64, f64) {
        if self.squares <= 0.0 {
            return (f64::NAN, f64::NAN);
        }
        let (areas, count) = (self.values.len() as f64, zones.len() as f64);
        let (mut between, mut squared_sizes) = (0.0, 0.0);
        for &zone in zones {
            let size = f64::from(zone.count_ones());
            between += each(zone).map(|u| self.values[u]).sum::<f64>().powi(2) / size;
            squared_sizes += size * size;
        }
        let share = (between / self.squares).clamp(0.0, 1.0);
        if zones.len() < 2 || areas <= count {
            return (share, f64::NAN);
        }
        let means = (between / (count - 1.0), (self.squares - between).max(0.0) / (areas - count));
        let typical = (areas - squared_sizes / areas) / (count - 1.0);
        (share, (means.0 - means.1) / (means.0 + (typical - 1.0) * means.1))
    }
}

fn each(mut units: Units) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let next = (units != 0).then(|| units.trailing_zeros() as usize);
        units &= units.wrapping_sub(1);
        next
    })
}

impl<'a> Meter<'a> {
    fn new(layer: &Layer, graph: &Graph, objective: &'a Objective, typical: &'a Typical, question: &Question) -> Result<Self, Error> {
        let measured = |v: &Option<Variable>| v.as_ref().map(|v| Measured::new(layer, v)).transpose();
        let after = |graph: &Graph| -> Later {
            (0..graph.len() as u32).map(|u| graph.borders(u).filter(|&(n, _)| n > u).map(|(n, border)| (1 << n, border)).collect()).collect()
        };
        let size = question.size.as_ref().map(|size| layer.numbers(size)).transpose()?;
        if size.as_ref().is_some_and(|s| s.iter().any(|&v| v < 0.0) || s.iter().sum::<f64>() <= 0.0) {
            return input("the field for the size of zones cannot be negative, or zero everywhere");
        }
        let mut edges = vec![Vec::new(); graph.len()];
        graph.edges().enumerate().for_each(|(e, (a, b, _))| edges[a as usize].push((e, 1 << b)));
        Ok(Self {
            edges,
            objective,
            typical,
            units: graph.len(),
            borders: after(graph),
            ties: objective.ties().iter().map(|(part, ties)| (*part, ties.edges().map(|e| e.2).sum(), after(ties))).collect(),
            border: graph.edges().map(|e| e.2).sum(),
            x: measured(&question.x)?,
            y: measured(&question.y)?,
            size,
        })
    }

    /// Counts the pairs of neighbours that a zoning separates.
    fn separate(&self, zones: &[Units], counts: &mut [u64]) {
        for &zone in zones {
            for &(edge, other) in each(zone).flat_map(|u| &self.edges[u]) {
                counts[edge] += u64::from(zone & other == 0);
            }
        }
    }

    fn measure(&self, zones: &[Units], room: &mut Room) -> Statistics {
        let mut found = [f64::NAN; STATISTICS.len()];
        let width = self.objective.width();
        room.sums.clear();
        room.sums.resize(zones.len() * width, 0.0);
        let mut inside = 0.0;
        for (&zone, sums) in zones.iter().zip(room.sums.chunks_mut(width)) {
            for u in each(zone) {
                sums.iter_mut().zip(self.objective.unit(u as u32)).for_each(|(s, v)| *s += v);
                inside += self.borders[u].iter().filter(|(n, _)| zone & n != 0).map(|(_, border)| border).sum::<f64>();
            }
        }
        let cut = (self.border - inside).max(0.0);
        let mut scores = self.objective.scores(&room.sums);
        for (part, all, ties) in &self.ties {
            let of = |zone: Units| each(zone).flat_map(|u| &ties[u]).filter(|(n, _)| zone & n != 0).map(|(_, tie)| tie).sum::<f64>();
            scores[*part] += (all - zones.iter().map(|&zone| of(zone)).sum::<f64>()).max(0.0);
        }
        (found[SCORE], found[COMBINED]) = self.typical.totals(&scores, cut);
        found[BORDER] = cut;
        if let Some(x) = &self.x {
            room.x.clear();
            room.x.extend(zones.iter().map(|&z| x.zone(z)));
            (found[SHARE[0]], found[INTRACLASS[0]]) = x.between(zones);
        }
        if let Some(y) = &self.y {
            room.y.clear();
            room.y.extend(zones.iter().map(|&z| y.zone(z)));
            (found[SHARE[1]], found[INTRACLASS[1]]) = y.between(zones);
        }
        room.sizes.clear();
        if let Some(size) = &self.size {
            room.sizes.extend(zones.iter().map(|&z| each(z).map(|u| size[u]).sum::<f64>()));
            found[SIZE] = variation(&room.sizes);
        }
        if self.x.is_some() && self.y.is_some() {
            found[COMPARED..SHARE[0]].copy_from_slice(&compare(room));
        }
        found
    }

    /// The statistics that also have a meaning for the areas themselves.
    fn areas(&self) -> Statistics {
        let mut found = [f64::NAN; STATISTICS.len()];
        if let (Some(x), Some(y)) = (&self.x, &self.y) {
            let sizes = self.size.clone().unwrap_or_default();
            let mut room = Room { x: x.values.clone(), y: y.values.clone(), sizes, ..Room::default() };
            found[COMPARED..SHARE[0]].copy_from_slice(&compare(&mut room));
        }
        if let Some(size) = &self.size {
            found[SIZE] = variation(size);
        }
        found
    }
}

/// Lists used for one zoning after another, to save making new ones.
#[derive(Default)]
struct Room {
    sums: Vec<f64>,
    x: Vec<f64>,
    y: Vec<f64>,
    /// Empty if the question names no size.
    sizes: Vec<f64>,
    ranks: [Vec<f64>; 2],
    order: Vec<usize>,
}

/// Coefficient of variation.
fn variation(sizes: &[f64]) -> f64 {
    let count = sizes.len() as f64;
    let mean = sizes.iter().sum::<f64>() / count;
    (sizes.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / count).sqrt() / mean
}

/// Pearson and Spearman correlation of `x` and `y`, the slope of `y` on `x` and
/// the share it explains, and then correlation and slope weighted by size.
/// With two zones a correlation is always 1 or -1, so it needs three.
fn compare(room: &mut Room) -> [f64; 6] {
    if room.x.len() < 3 {
        return [f64::NAN; 6];
    }
    let (pearson, slope) = line(&room.x, &room.y, |_| 1.0);
    // Zones of size 0 have no weight, so they do not make up the three.
    let (heavy, heavy_slope) = if room.sizes.iter().filter(|&&s| s > 0.0).count() < 3 {
        (f64::NAN, f64::NAN)
    } else {
        line(&room.x, &room.y, |i| room.sizes[i])
    };
    for (ranks, values) in room.ranks.iter_mut().zip([&room.x, &room.y]) {
        room.order.clear();
        room.order.extend(0..values.len());
        room.order.sort_unstable_by(|&a, &b| values[a].total_cmp(&values[b]));
        ranks.clear();
        ranks.resize(values.len(), 0.0);
        // Equal values share the average of their ranks.
        let mut from = 0;
        while from < values.len() {
            let same = room.order[from..].iter().take_while(|&&i| values[i] == values[room.order[from]]).count();
            for &i in &room.order[from..from + same] {
                ranks[i] = from as f64 + (same - 1) as f64 / 2.0;
            }
            from += same;
        }
    }
    let spearman = line(&room.ranks[0], &room.ranks[1], |_| 1.0).0;
    [pearson, spearman, slope, pearson * pearson, heavy, heavy_slope]
}

/// Weighted Pearson correlation and slope, not numbers if a list has one value only.
fn line(x: &[f64], y: &[f64], weight: impl Fn(usize) -> f64) -> (f64, f64) {
    let all = (0..x.len()).map(&weight).sum::<f64>();
    let mean = |v: &[f64]| v.iter().enumerate().map(|(i, v)| weight(i) * v).sum::<f64>() / all;
    let (mx, my) = (mean(x), mean(y));
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for (i, (x, y)) in x.iter().zip(y).enumerate() {
        let (x, y, w) = (x - mx, y - my, weight(i));
        (xx, yy, xy) = (xx + w * x * x, yy + w * y * y, xy + w * x * y);
    }
    // Rounding leaves tiny differences between equal values.
    let varies = |squares: f64, mean: f64| squares > all * (mean * 1e-12).powi(2);
    let slope = if varies(xx, mx) { xy / xx } else { f64::NAN };
    let pearson = if varies(xx, mx) && varies(yy, my) { (xy / (xx * yy).sqrt()).clamp(-1.0, 1.0) } else { f64::NAN };
    (pearson, slope)
}

/// A score and the number of its zoning, in order of both.
#[derive(Clone, Copy, PartialEq)]
struct Scored(f64, u128);

impl Eq for Scored {}

impl Ord for Scored {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}

impl PartialOrd for Scored {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Running account of one statistic.
#[derive(Clone, Copy)]
struct Account {
    count: u64,
    mean: f64,
    squares: f64,
    least: Scored,
    most: Scored,
}

impl Account {
    const EMPTY: Self =
        Self { count: 0, mean: 0.0, squares: 0.0, least: Scored(f64::INFINITY, 0), most: Scored(f64::NEG_INFINITY, 0) };

    fn add(&mut self, value: f64, number: u128) {
        if value.is_nan() {
            return;
        }
        self.count += 1;
        let gap = value - self.mean;
        self.mean += gap / self.count as f64;
        self.squares += gap * (value - self.mean);
        if value < self.least.0 {
            self.least = Scored(value, number);
        }
        if value > self.most.0 {
            self.most = Scored(value, number);
        }
    }

    fn join(&mut self, other: &Self) {
        if other.count == 0 {
            return;
        }
        let (a, b) = (self.count as f64, other.count as f64);
        let gap = other.mean - self.mean;
        self.mean += gap * b / (a + b);
        self.squares += other.squares + gap * gap * a * b / (a + b);
        self.count += other.count;
        if other.least.0 < self.least.0 {
            self.least = other.least;
        }
        if other.most.0 > self.most.0 {
            self.most = other.most;
        }
    }
}

struct Tally {
    accounts: [Account; STATISTICS.len()],
    /// The best so far, worst on top.
    best: BinaryHeap<Scored>,
    better: u64,
}

impl Tally {
    fn new() -> Self {
        Self { accounts: [Account::EMPTY; STATISTICS.len()], best: BinaryHeap::new(), better: 0 }
    }

    fn keep(&mut self, scored: Scored, keep: usize) {
        if self.best.len() < keep {
            self.best.push(scored);
        } else if let Some(mut worst) = self.best.peek_mut()
            && scored < *worst
        {
            *worst = scored;
        }
    }
}

/// The zonings to go through: all of them, or some by their numbers.
enum Source<'a> {
    All(&'a Zonings),
    Some(&'a Zonings, &'a [u128]),
}

impl Source<'_> {
    /// Goes through the zonings on all processors. Each part gives a result, and
    /// these reach `join` in order, so rounding is the same on every computer.
    fn each<T: Send>(
        &self,
        control: &Control,
        round: usize,
        new: impl Fn() -> T + Sync,
        each: impl Fn(&mut T, u128, &[Units], &mut Room) + Sync,
        mut join: impl FnMut(T),
    ) -> Result<(), Error> {
        /// Parts done together. Their results wait in memory for each other.
        const TOGETHER: usize = 256;
        match self {
            Source::All(zonings) => {
                let shares = zonings.shares((zonings.count() / 2000).max(500));
                for (done, some) in shares.chunks(TOGETHER).enumerate() {
                    let results: Vec<T> = some.par_iter().map(|share| {
                        let (mut result, mut room, mut number) = (new(), Room::default(), share.first);
                        if !control.is_cancelled() {
                            zonings.visit(share, &mut |zones| {
                                each(&mut result, number, zones, &mut room);
                                number += 1;
                            });
                        }
                        result
                    }).collect();
                    results.into_iter().for_each(&mut join);
                    control.reach(round * shares.len() + done * TOGETHER + some.len(), ROUNDS * shares.len());
                    if control.is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                }
            }
            Source::Some(zonings, numbers) => {
                let results: Vec<T> = numbers.par_chunks(1000).map(|some| {
                    let (mut result, mut room) = (new(), Room::default());
                    some.iter().for_each(|&n| each(&mut result, n, &zonings.zoning(n), &mut room));
                    result
                }).collect();
                results.into_iter().for_each(&mut join);
                control.reach(round + 1, ROUNDS);
            }
        }
        if control.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
}

/// How many zonings a map has with these settings, or nothing if it is too
/// large or too wide to count them.
pub fn count_zonings(graph: &Graph, spec: &Spec, control: &Control) -> Result<Option<u128>, Error> {
    Ok(Zonings::new(graph, spec.zones, spec.fewest, control)?.map(|z| z.count()))
}

/// Studies all zonings of the map, or a fair sample when there are too many.
pub fn study(layer: &Layer, graph: &Graph, spec: &Spec, question: &Question, control: &Control) -> Result<Study, Error> {
    study_within(&LIMITS, layer, graph, spec, question, control)
}

fn study_within(limits: &Limits, layer: &Layer, graph: &Graph, spec: &Spec, question: &Question, control: &Control) -> Result<Study, Error> {
    if graph.len() > MOST_UNITS {
        return input(format!("only maps of up to {MOST_UNITS} areas can be studied like this"));
    }
    let objective = spec.objective(layer)?;
    let settings = spec.settings();
    // The usual search, to see how good it is, and as a start for the proof.
    let search = design_with(graph, &objective, &settings, control)?.remove(0);
    let typical = Typical::find(graph, &objective, &settings, control)?;
    let meter = Meter::new(layer, graph, &objective, &typical, question)?;
    let zonings = Zonings::new(graph, spec.zones, spec.fewest, control)?;
    let count = zonings.as_ref().map(Zonings::count);
    let complete = count.is_some_and(|c| c <= limits.visits);
    let mut numbers = Vec::new();
    if let Some(count) = count {
        let (many, seed) = if complete { (limits.keep as u128, 1) } else { (limits.draws, 2) };
        numbers = draw(count, many, spec.seed, seed);
    }
    // Rounding differs with the order of adding up, so this must not count as better.
    let limit = search.combined - 1e-9 * search.combined.abs().max(1e-3);
    let keep = match count {
        Some(count) if count <= limits.keep_all && complete => count as usize,
        _ if complete => limits.keep,
        _ => 0,
    };

    let mut total = Tally::new();
    let mut spreads = Vec::new();
    let mut certainty = Certainty::new(graph.edge_count());
    if let Some(zonings) = &zonings {
        let source = if complete { Source::All(zonings) } else { Source::Some(zonings, &numbers) };
        source.each(
            control,
            0,
            Tally::new,
            |tally, number, zones, room| {
                let found = meter.measure(zones, room);
                tally.accounts.iter_mut().zip(found).for_each(|(a, v)| a.add(v, number));
                tally.better += u64::from(found[COMBINED] < limit);
                tally.keep(Scored(found[COMBINED], number), keep);
            },
            |tally| {
                total.accounts.iter_mut().zip(&tally.accounts).for_each(|(a, b)| a.join(b));
                total.better += tally.better;
                tally.best.into_iter().for_each(|scored| total.keep(scored, keep));
            },
        )?;
        let mut classes = vec![[0u64; FINE]; STATISTICS.len()];
        let accounts = total.accounts;
        source.each(
            control,
            1,
            || (vec![[0u64; FINE]; STATISTICS.len()], Certainty::new(graph.edge_count())),
            |(classes, certainty), _, zones, room| {
                let found = meter.measure(zones, room);
                if let Some(place) = Certainty::place(found[COMBINED], accounts[COMBINED].least.0) {
                    certainty.zonings[place] += 1;
                    meter.separate(zones, &mut certainty.separated[place]);
                }
                for ((class, value), account) in classes.iter_mut().zip(found).zip(&accounts) {
                    if !value.is_nan() {
                        let share = (value - account.least.0) / (account.most.0 - account.least.0);
                        // Only one value gives a share that is not a number, which becomes 0.
                        class[((share * FINE as f64) as usize).min(FINE - 1)] += 1;
                    }
                }
            },
            |(some, borders)| {
                classes.iter_mut().flatten().zip(some.into_iter().flatten()).for_each(|(a, b)| *a += b);
                certainty.join(&borders);
            },
        )?;
        let areas = meter.areas();
        for (s, (account, classes)) in accounts.iter().zip(&classes).enumerate() {
            if account.count > 0 {
                spreads.push(spread(s, account, classes, areas[s]));
            }
        }
    }

    let mut room = Room::default();
    let mut kept = |why: Kept, rank: usize, zones: &[Units]| KeptZoning {
        kept: why,
        rank,
        zone_of: labels(zones, meter.units),
        statistics: meter.measure(zones, &mut room),
    };
    let (mut list, mut proven) = (Vec::new(), complete);
    if complete {
        let zonings = zonings.as_ref().expect("counted");
        for (rank, scored) in (1..).zip(total.best.into_sorted_vec()) {
            list.push(kept(Kept::Best, rank, &zonings.zoning(scored.1)));
        }
    } else {
        let found;
        (found, proven) = improve_whole(graph, &objective, &typical, spec.fewest, spec.zones, limit, PROOF_STEPS, control);
        if control.is_cancelled() {
            return Err(Error::Cancelled);
        }
        list.push(kept(Kept::Best, 1, &found.unwrap_or_else(|| masks(&search))));
    }
    if let Some(zonings) = &zonings {
        for (s, account) in total.accounts.iter().enumerate().filter(|(s, a)| a.count > 0 && *s != COMBINED) {
            list.push(kept(Kept::Lowest(s), 1, &zonings.zoning(account.least.1)));
            list.push(kept(Kept::Highest(s), 1, &zonings.zoning(account.most.1)));
        }
        if Some(keep as u128) != count {
            for (rank, &number) in (1..).zip(numbers.iter().take(limits.keep)) {
                list.push(kept(Kept::Random, rank, &zonings.zoning(number)));
            }
        }
    }
    let findings = Findings {
        count: count.map(|c| c.to_string()),
        studied: total.accounts[COMBINED].count,
        complete,
        proven,
        best: list[0].statistics[COMBINED],
        search: search.combined,
        better_than_search: total.better,
        spreads,
    };
    Ok(Study { findings, certainty: complete.then_some(certainty), zonings: list })
}

/// Different numbers below `count`, in random order, or all if there are few.
fn draw(count: u128, many: u128, seed: u64, stream: u64) -> Vec<u128> {
    if count <= many {
        return (0..count).collect();
    }
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(stream);
    let mut seen = BTreeSet::new();
    let mut numbers = Vec::with_capacity(many as usize);
    while (numbers.len() as u128) < many {
        let number = rng.random_range(0..count);
        if seen.insert(number) {
            numbers.push(number);
        }
    }
    numbers
}

fn spread(statistic: usize, account: &Account, classes: &[u64], areas: f64) -> Spread {
    let (least, most) = (account.least.0, account.most.0);
    let percentile = |share: f64| {
        let wanted = share * account.count as f64;
        let mut before = 0.0;
        for (i, &count) in classes.iter().enumerate() {
            if before + count as f64 >= wanted && count > 0 {
                let place = i as f64 + (wanted - before) / count as f64;
                return least + (most - least) * place / FINE as f64;
            }
            before += count as f64;
        }
        most
    };
    Spread {
        statistic: STATISTICS[statistic].into(),
        defined: account.count,
        least,
        most,
        mean: account.mean,
        deviation: (account.squares / account.count as f64).max(0.0).sqrt(),
        percentiles: [0.05, 0.25, 0.5, 0.75, 0.95].map(percentile),
        bins: classes.chunks(FINE / BINS).map(|c| c.iter().sum()).collect(),
        areas: (!areas.is_nan()).then_some(areas),
    }
}

/// Numbers the zones by the first area in each.
fn labels(zones: &[Units], units: usize) -> Vec<u32> {
    let mut zones = zones.to_vec();
    zones.sort_unstable_by_key(|z| z.trailing_zeros());
    let zone = |u: usize| zones.iter().position(|z| z >> u & 1 == 1).expect("every area has a zone") as u32;
    (0..units).map(zone).collect()
}

fn masks(outcome: &Outcome) -> Vec<Units> {
    let partition: &Partition = &outcome.partition;
    let mut zones = vec![0; partition.zones()];
    partition.zone_of().iter().enumerate().for_each(|(u, &z)| zones[z as usize] |= 1 << u);
    zones
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        spec::{Aim, ContiguitySpec, Criterion},
        table::{Column, Value},
    };
    use std::collections::HashSet;

    const WIDE: u32 = 4;

    /// A small map with made-up counts: 4 areas wide, borders of several lengths.
    fn map(units: u32, salt: u32) -> (Layer, Graph) {
        let value = |u: u32, k: u32| ((u + 1) * (salt * 7919 + k * 104_729 + 31) % 1009) as i64;
        let field = |name: &str, f: &dyn Fn(u32) -> i64| Column { name: name.into(), values: (0..units).map(|u| Value::Integer(f(u))).collect() };
        let square = |u: u32| {
            let (x, y) = (f64::from(u % WIDE), f64::from(u / WIDE));
            vec![vec![vec![[x, y], [x, y + 1.0], [x + 1.0, y + 1.0], [x + 1.0, y], [x, y]]]]
        };
        let layer = Layer {
            ids: (0..units).map(|u| u.to_string()).collect(),
            shapes: (0..units).map(square).collect(),
            columns: vec![field("pop", &|u| 100 + value(u, 1)), field("ill", &|u| value(u, 2) / 20), field("old", &|u| value(u, 3) / 10)],
            crs: None,
            flows: vec![("moves".into(), (0..units).flat_map(|a| (0..units).map(move |b| (a, b, f64::from((a * 7 + b * 5 + salt) % 11)))).collect())],
        };
        let edges = (0..units).flat_map(|u| {
            let right = (u % WIDE + 1 < WIDE && u + 1 < units).then_some((u, u + 1, 1.0 + f64::from(u % 3)));
            right.into_iter().chain((u + WIDE < units).then_some((u, u + WIDE, 2.0)))
        });
        (layer, Graph::from_edges(units as usize, edges.collect::<Vec<_>>()))
    }

    fn spec(aims: Vec<Aim>, zones: usize, fewest: usize) -> Spec {
        Spec {
            criteria: aims.into_iter().map(|aim| Criterion { aim, weight: 1.0 }).collect(),
            zones, compactness: 0.1, runs: 10, seed: 1, max_sweeps: 1000, contiguity: ContiguitySpec::default(),
            graphics_card: None, annealing: true, exact_groups: true, fewest, balance: true,
        }
    }

    fn aims() -> Vec<Vec<Aim>> {
        let equal = Aim::EqualTotals { field: "pop".into(), squared: false };
        let similar = Aim::SimilarValues { field: "ill".into(), per: Some("pop".into()), log: false };
        let rates = Aim::SimilarRates { cases: "ill".into(), population: "pop".into(), chi_square: false };
        let moves = |beyond_chance| Aim::MovesInside { flows: "moves".into(), beyond_chance };
        vec![
            vec![equal.clone()], vec![similar.clone()], vec![rates.clone()], vec![equal.clone(), similar, rates],
            vec![moves(true)], vec![equal, moves(false), moves(true)],
        ]
    }

    fn question() -> Question {
        let per = |field: &str| Some(Variable { field: field.into(), per: Some("pop".into()) });
        Question { x: per("old"), y: per("ill"), size: Some("pop".into()) }
    }

    fn close(a: f64, b: f64, what: &str) {
        assert!(a.is_nan() && b.is_nan() || (a - b).abs() <= 1e-7 * a.abs().max(1.0), "{what}: {a} against {b}");
    }

    /// Worked out anew from textbook formulas, with nothing taken from above.
    fn textbook(layer: &Layer, graph: &Graph, zone_of: &[u32], zones: usize) -> Statistics {
        let [pop, ill, old] = ["pop", "ill", "old"].map(|f| layer.numbers(f).unwrap());
        let total = |v: &[f64]| (0..zones).map(|z| (0..v.len()).filter(|&u| zone_of[u] == z as u32).map(|u| v[u]).sum()).collect::<Vec<f64>>();
        let ratio = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a / b).collect::<Vec<f64>>();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let covariance = |a: &[f64], b: &[f64]| mean(&ratio(a, &vec![1.0; a.len()]).iter().zip(b).map(|(x, y)| x * y).collect::<Vec<_>>()) - mean(a) * mean(b);
        let correlation = |a: &[f64], b: &[f64]| covariance(a, b) / (covariance(a, a) * covariance(b, b)).sqrt();
        let ranks = |v: &[f64]| v.iter().map(|a| v.iter().filter(|b| *b < a).count() as f64 + v.iter().filter(|b| *b == a).count() as f64 / 2.0).collect::<Vec<f64>>();
        let (x, y) = (ratio(&total(&old), &total(&pop)), ratio(&total(&ill), &total(&pop)));
        let anova = |v: Vec<f64>| {
            let sizes = total(&vec![1.0; v.len()]);
            let means = ratio(&total(&v), &sizes);
            let within: f64 = v.iter().zip(zone_of).map(|(v, &z)| (v - means[z as usize]).powi(2)).sum();
            let all: f64 = v.iter().map(|a| (a - mean(&v)).powi(2)).sum();
            let (n, k) = (v.len() as f64, zones as f64);
            let (msb, msw) = ((all - within) / (k - 1.0), within / (n - k));
            let n0 = (n - sizes.iter().map(|s| s * s).sum::<f64>() / n) / (k - 1.0);
            // The variance between zones, as a share of it and that within.
            let between = (msb - msw) / n0;
            (1.0 - within / all, between / (between + msw))
        };
        let (share_x, icc_x) = anova(ratio(&old, &pop));
        let (share_y, icc_y) = anova(ratio(&ill, &pop));
        let sizes = total(&pop);
        let cut = graph.edges().filter(|e| zone_of[e.0 as usize] != zone_of[e.1 as usize]).map(|e| e.2).sum();
        let r = correlation(&x, &y);
        let (rank, slope) = (correlation(&ranks(&x), &ranks(&y)), covariance(&x, &y) / covariance(&x, &x));
        // Weighting is the same as having each zone as many times as it has people.
        let people = |v: &[f64]| (0..zones).flat_map(|z| vec![v[z]; sizes[z] as usize]).collect::<Vec<f64>>();
        let (many_x, many_y) = (people(&x), people(&y));
        let (heavy, heavy_slope) = (correlation(&many_x, &many_y), covariance(&many_x, &many_y) / covariance(&many_x, &many_x));
        [f64::NAN, cut, r, rank, slope, r * r, heavy, heavy_slope, share_x, share_y, icc_x, icc_y, covariance(&sizes, &sizes).sqrt() / mean(&sizes), f64::NAN]
    }

    #[test]
    fn every_zoning_is_kept_with_the_right_statistics() {
        for (salt, aims) in (0..).zip(aims()) {
            let (layer, graph) = map(13, salt);
            let spec = spec(aims, 4, 2);
            let done = study(&layer, &graph, &spec, &question(), &Control::default()).unwrap();
            let f = &done.findings;
            let objective = spec.objective(&layer).unwrap();
            let typical = Typical::find(&graph, &objective, &spec.settings(), &Control::default()).unwrap();
            let all: Vec<&KeptZoning> = done.zonings.iter().filter(|z| z.kept == Kept::Best).collect();
            assert!(f.complete && f.proven && f.count == Some(all.len().to_string()) && f.studied == all.len() as u64);
            assert!(all.len() > 100, "{}", all.len());
            assert_eq!(all.iter().map(|z| &z.zone_of).collect::<HashSet<_>>().len(), all.len());
            for z in &all {
                let outcome = typical.outcome(&graph, &objective, Partition::new(&graph, z.zone_of.clone(), 4).unwrap(), 0, 0, true);
                close(z.statistics[SCORE], outcome.score, "score");
                close(z.statistics[COMBINED], outcome.combined, "combined");
                for (s, right) in textbook(&layer, &graph, &z.zone_of, 4).into_iter().enumerate().filter(|(s, _)| ![SCORE, COMBINED].contains(s)) {
                    close(z.statistics[s], right, STATISTICS[s]);
                }
            }
            assert!(all.is_sorted_by_key(|z| Scored(z.statistics[COMBINED], 0)) || all.windows(2).all(|w| w[0].statistics[COMBINED] <= w[1].statistics[COMBINED] + 1e-12));
            assert!(f.best <= f.search + 1e-9);
            for percent in [1, 5, 20] {
                let good: Vec<_> = all.iter().filter(|z| z.statistics[COMBINED] <= f.best * (1.0 + percent as f64 / 100.0)).collect();
                let (zonings, shares) = done.certainty.as_ref().unwrap().within(percent);
                assert_eq!(zonings, good.len() as u64);
                for ((a, b, _), share) in graph.edges().zip(shares) {
                    let apart = good.iter().filter(|z| z.zone_of[a as usize] != z.zone_of[b as usize]).count();
                    close(share, apart as f64 / good.len() as f64, "share");
                }
            }
            assert_eq!(f.better_than_search, all.iter().filter(|z| z.statistics[COMBINED] < f.search - 1e-9 * f.search).count() as u64);
            assert_eq!(f.spreads.len(), STATISTICS.len());
            for (s, spread) in f.spreads.iter().enumerate() {
                let mut values: Vec<f64> = all.iter().map(|z| z.statistics[s]).filter(|v| !v.is_nan()).collect();
                values.sort_by(f64::total_cmp);
                let (n, mean) = (values.len() as f64, values.iter().sum::<f64>() / values.len() as f64);
                assert_eq!((spread.defined, spread.bins.iter().sum::<u64>()), (values.len() as u64, values.len() as u64));
                close(spread.least, values[0], "least");
                close(spread.most, values[values.len() - 1], "most");
                close(spread.mean, mean, "mean");
                close(spread.deviation, (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt(), "deviation");
                for (p, share) in spread.percentiles.iter().zip([0.05, 0.25, 0.5, 0.75, 0.95]) {
                    let right = values[((share * n).ceil() as usize).max(1) - 1];
                    assert!((p - right).abs() <= 1.01 * (spread.most - spread.least) / FINE as f64 + 1e-12, "{}: {p} against {right}", spread.statistic);
                }
                for (why, end) in [(Kept::Lowest(s), spread.least), (Kept::Highest(s), spread.most)] {
                    let found = done.zonings.iter().find(|z| z.kept == why);
                    assert_eq!(found.is_some(), s != COMBINED);
                    found.inspect(|z| close(z.statistics[s], end, "end"));
                }
            }
        }
    }

    #[test]
    fn samples_are_fair_and_the_best_can_still_be_proven() {
        for (salt, aims) in (0..).zip(aims()) {
            let (layer, graph) = map(16, salt);
            let spec = spec(aims, 4, 2);
            let run = |limits: &Limits| study_within(limits, &layer, &graph, &spec, &question(), &Control::default()).unwrap();
            let full = run(&LIMITS);
            let part = run(&Limits { visits: 10, draws: 4000, keep_all: 10, keep: 50 });
            assert!(part.certainty.is_none() && !part.findings.complete && part.findings.proven && part.findings.studied == 4000);
            assert_eq!(part.findings.count, full.findings.count);
            close(part.findings.best, full.findings.best, "best");
            for (a, b) in part.findings.spreads.iter().zip(&full.findings.spreads) {
                // Five standard errors.
                assert!((a.mean - b.mean).abs() < 5.0 * b.deviation / 4000f64.sqrt(), "{}: {} against {}", a.statistic, a.mean, b.mean);
                assert!(a.least >= b.least - 1e-9 && a.most <= b.most + 1e-9);
            }
            let few = run(&Limits { visits: u128::MAX, draws: 10, keep_all: 10, keep: 50 });
            assert_eq!(few.findings, full.findings);
            for why in [Kept::Best, Kept::Random] {
                assert_eq!(few.zonings.iter().filter(|z| z.kept == why).count(), 50);
            }
            for (a, b) in few.zonings.iter().zip(&full.zonings).take(50) {
                assert_eq!((&a.zone_of, a.rank), (&b.zone_of, b.rank));
            }
        }
    }

    #[test]
    fn statistics_without_a_meaning_are_left_out() {
        let (layer, graph) = map(8, 1);
        let one = |zones, question: &Question| study(&layer, &graph, &spec(aims().remove(0), zones, 1), question, &Control::default()).unwrap();
        // Two zones always correlate perfectly.
        let two = one(2, &question()).findings;
        assert!(two.spreads.iter().all(|s| !["pearson", "spearman", "slope", "r_squared", "pearson_weighted", "slope_weighted"].contains(&&s.statistic[..])));
        let plain = one(3, &Question::default()).findings;
        assert_eq!(plain.spreads.iter().map(|s| &s.statistic[..]).collect::<Vec<_>>(), ["score", "border_length", "combined"]);
        // More zones than this map has room for.
        assert!(study(&layer, &graph, &spec(aims().remove(0), 5, 2), &question(), &Control::default()).is_err());
        let control = Control::default();
        control.cancel();
        assert!(matches!(study(&layer, &graph, &spec(aims().remove(0), 3, 1), &question(), &control), Err(Error::Cancelled)));
    }
}
