//! Trying a range of zone numbers, to help choose one.
//!
//! The usual BIC charges for each extra zone, but not for the search having
//! picked the best of very many zonings. With a good search it therefore finds
//! "zones" in pure noise. Here the same search is also run on maps whose values
//! have been shuffled between areas. Whatever fit it reaches there is luck, and
//! is taken off before BIC's own charge is applied.

use crate::{
    error::{Error, input},
    graph::Graph,
    layer::Layer,
    search::{Control, design_with},
    spec::{Aim, Spec},
    table::Column,
};
use rand::{SeedableRng, seq::SliceRandom};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use rayon::prelude::*;
use std::collections::BTreeMap;

/// What each extra zone must earn, after luck is taken off.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    /// Bayesian information criterion: the logarithm of the number of areas.
    #[default]
    Bic,
    /// Akaike's criterion: 2, which allows more zones.
    Aic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub lowest: usize,
    pub highest: usize,
    pub measure: Measure,
    /// Number of shuffled maps to compare with.
    pub shuffles: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Curve {
    /// In order of zones.
    pub points: Vec<Point>,
    /// Shuffled maps that look at least as patterned as the real one when
    /// their own best number of zones is chosen in the same way. Absent when
    /// the criteria are not a statistical model.
    pub lucky: Option<usize>,
}

/// The best zoning found for one number of zones.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    pub zones: usize,
    /// As [`crate::Outcome::score`].
    pub score: f64,
    /// As [`crate::Outcome::relative`].
    pub relative: Vec<f64>,
    pub border_length: f64,
    /// Absent when the criteria do not amount to a statistical model.
    pub evidence: Option<Evidence>,
}

/// Lower is better. Both are 0 for a single zone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Evidence {
    pub bic: f64,
    pub aic: f64,
}

impl Evidence {
    pub fn get(&self, measure: Measure) -> f64 {
        match measure {
            Measure::Bic => self.bic,
            Measure::Aic => self.aic,
        }
    }

    /// From log scores: this map's, and those of the shuffled maps.
    fn new(own: f64, shuffled: impl ExactSizeIterator<Item = f64>, zones: usize, areas: usize) -> Option<Self> {
        let (n, extra, count) = (areas as f64, zones as f64 - 1.0, shuffled.len() as f64);
        // Minus twice the log likelihood ratio, with the spread estimated from
        // the data. That also allows for rates varying more than Poisson.
        let misfit = n * (own - shuffled.sum::<f64>() / count);
        misfit.is_finite().then(|| Self { bic: misfit + extra * n.ln(), aic: misfit + 2.0 * extra })
    }
}

impl Spec {
    /// Whether BIC and AIC apply: one criterion that is a likelihood. Equal
    /// totals, chi-square and weighted mixtures are not.
    pub fn is_model(&self) -> bool {
        matches!(
            self.criteria.as_slice(),
            [only] if matches!(only.aim, Aim::SimilarValues { .. } | Aim::SimilarRates { chi_square: false, .. })
        )
    }
}

/// Designs zones for numbers across the range, evenly spaced by ratio, then
/// looks more closely around the best.
pub fn explore(layer: &Layer, graph: &Graph, spec: &Spec, range: &Range, control: &Control) -> Result<Curve, Error> {
    const FIRST: usize = 20;
    const CLOSER: usize = 8;
    // Annealing finds more luck than the shuffled maps can take off again. On
    // maps with 4 real zones it raised the usual suggestion from 5 to 8.
    // The graphics card merges many zones at a time, which finds more luck in
    // shuffled maps with over about 200 zones. Suggestions then came out lower
    // and less steady, so only the CPU is used.
    let spec = &Spec { annealing: false, exact_groups: false, graphics_card: None, ..spec.clone() };
    let (lowest, highest) = (range.lowest, range.highest);
    if lowest == 0 || lowest >= highest || highest > graph.len() {
        return input(format!("the range must go from a lower to a higher number of zones, up to {}", graph.len()));
    }
    if spec.is_model() && range.shuffles < 2 {
        return input("at least two shuffled maps are needed");
    }
    let shuffled: Vec<Layer> = if spec.is_model() {
        (0..range.shuffles).map(|i| shuffle(layer, spec, i as u64)).collect::<Result<_, _>>()?
    } else {
        vec![]
    };
    let whole: f64 = spec.criteria.iter().map(|c| c.weight).sum();
    let shares: Vec<f64> = spec.criteria.iter().map(|c| c.weight / whole).collect();
    let mut points = BTreeMap::new();
    // Log scores of the shuffled maps at each number of zones.
    let mut logs: Vec<(usize, Vec<f64>)> = Vec::new();
    let mut wanted = spread(lowest, highest, FIRST);
    let mut looks = 0;
    while !wanted.is_empty() {
        control.plan(wanted.len() * (1 + shuffled.len()) * spec.settings().work());
        // The real map comes first for each number of zones, then the shuffled ones.
        let maps: Vec<&Layer> = std::iter::once(layer).chain(&shuffled).collect();
        let search = |i: usize| {
            let spec = Spec { zones: wanted[i / maps.len()], ..spec.clone() };
            let objective = spec.objective(maps[i % maps.len()])?;
            Ok(design_with(graph, &objective, &spec.settings(), control)?.swap_remove(0))
        };
        let count = wanted.len() * maps.len();
        let mut found = (0..count).into_par_iter().map(search).collect::<Result<Vec<_>, Error>>()?.into_iter();
        for &zones in &wanted {
            let real = found.next().expect("one for each search");
            let lucky: Vec<f64> = found.by_ref().take(shuffled.len()).map(|o| o.score.ln()).collect();
            let evidence = if lucky.is_empty() {
                None
            } else {
                Evidence::new(real.score.ln(), lucky.iter().copied(), zones, layer.len())
            };
            logs.push((zones, lucky));
            // The balance between goals differs with the number of zones, so the
            // plain weights are used to compare them.
            let score = match real.relative.as_slice() {
                [_] => real.score,
                several => several.iter().zip(&shares).map(|(r, w)| r * w).sum(),
            };
            points.insert(zones, Point { zones, score, relative: real.relative, border_length: real.cut, evidence });
        }
        // One closer look around the best, and then at the best itself. Looking
        // again and again where the curve happens to be low would chase luck.
        looks += 1;
        wanted = suggest(points.values(), range.measure).map_or(vec![], |best| {
            let at = best.exact.clamp(lowest, highest);
            let near = if looks == 1 { spread((at / 2).max(lowest), (at * 2).min(highest), CLOSER) } else { vec![at] };
            near.into_iter().filter(|z| looks <= 2 && !points.contains_key(z)).collect()
        });
    }
    let lowest = |values: &mut dyn Iterator<Item = Evidence>| {
        values.map(|e| e.get(range.measure)).fold(f64::INFINITY, f64::min)
    };
    let lucky = spec.is_model().then(|| {
        let real = lowest(&mut points.values().filter_map(|p| p.evidence));
        // Each shuffled map is compared with the others, as the real one was.
        let pattern = |i: usize| {
            lowest(&mut logs.iter().filter_map(|(zones, logs)| {
                let others: Vec<f64> = logs.iter().enumerate().filter(|l| l.0 != i).map(|l| *l.1).collect();
                Evidence::new(logs[i], others.into_iter(), *zones, layer.len())
            }))
        };
        (0..shuffled.len()).filter(|&i| pattern(i) <= real).count()
    });
    Ok(Curve { points: points.into_values().collect(), lucky })
}

/// The fields a spec uses, with whole rows dealt out to areas at random. Fields
/// stay together, so a rate keeps its own population.
fn shuffle(layer: &Layer, spec: &Spec, seed: u64) -> Result<Layer, Error> {
    let mut order: Vec<usize> = (0..layer.len()).collect();
    order.shuffle(&mut ChaCha8Rng::seed_from_u64(seed));
    let mut columns: Vec<Column> = Vec::new();
    for name in spec.criteria.iter().flat_map(|c| c.aim.fields()) {
        let column = crate::table::column(&layer.columns, name)?;
        if columns.iter().all(|c| c.name != column.name) {
            let values = order.iter().map(|&i| column.values[i].clone()).collect();
            columns.push(Column { name: column.name.clone(), values });
        }
    }
    Ok(Layer { ids: layer.ids.clone(), shapes: vec![], columns, crs: None, flows: vec![] })
}

/// Up to `count` whole numbers from `low` to `high`, evenly spaced by ratio.
fn spread(low: usize, high: usize, count: usize) -> Vec<usize> {
    let ratio = high as f64 / low as f64;
    let mut values: Vec<usize> =
        (0..count).map(|i| (low as f64 * ratio.powf(i as f64 / (count - 1) as f64)).round() as usize).collect();
    values.dedup();
    values
}

/// The number of zones that the curve speaks for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    /// Of the numbers tried, the one where the smoothed curve is lowest.
    pub zones: usize,
    /// Fewest and most zones that do about as well: the curve is higher there
    /// by no more than twice the usual distance of the points from it.
    pub from: usize,
    pub to: usize,
    /// The smoothed curve at each point.
    pub smooth: Vec<f64>,
    /// Where the smoothed curve is lowest, also between the numbers tried.
    #[serde(skip)]
    exact: usize,
}

/// Picks the best number of zones by the measure, if it applies.
///
/// Each point owes something to the luck of its searches, which on large maps
/// can outweigh a hundred zones. So a smooth curve is drawn through the points,
/// and its lowest place is used instead of the lowest point.
pub fn suggest<'a>(points: impl IntoIterator<Item = &'a Point>, measure: Measure) -> Option<Suggestion> {
    let (zones, values): (Vec<usize>, Vec<f64>) =
        points.into_iter().filter_map(|p| p.evidence.map(|e| (p.zones, e.get(measure)))).unzip();
    let x: Vec<f64> = zones.iter().map(|&z| (z as f64).ln()).collect();
    let lowest = |v: &[f64]| (0..v.len()).min_by(|&a, &b| v[a].total_cmp(&v[b]));
    let smooth: Vec<f64> = x.iter().map(|&at| smoothed(&x, &values, at)).collect();
    let best = lowest(&smooth)?;
    // One zone always has the value 0. Without a better one there is no pattern.
    if zones[0] == 1 && smooth[best] >= 0.0 {
        return Some(Suggestion { zones: 1, from: 1, to: 1, smooth, exact: 1 });
    }
    let near: Vec<usize> = (0..x.len()).filter(|&i| (x[i] - x[best]).abs() <= WIDTH).collect();
    // The curve takes up about three points' worth of freedom.
    let noise = (near.iter().map(|&i| (values[i] - smooth[i]).powi(2)).sum::<f64>() / near.len().saturating_sub(3).max(1) as f64).sqrt();
    let good = |i: &usize| smooth[*i] <= smooth[best] + 2.0 * noise;
    let from = (0..=best).rev().take_while(good).last().unwrap_or(best);
    let to = (best..x.len()).take_while(good).last().unwrap_or(best);
    // The lowest place is next to the lowest of the points.
    let (low, high) = (zones[best.saturating_sub(1)], zones[(best + 1).min(x.len() - 1)]);
    let between: Vec<f64> = (low..=high).map(|z| smoothed(&x, &values, (z as f64).ln())).collect();
    let exact = low + lowest(&between)?;
    Some(Suggestion { zones: zones[best], from: zones[from], to: zones[to], smooth, exact })
}

/// Reach of the smoothing to either side, as the logarithm of a ratio: points
/// with up to 2.7 times as many or as few zones count, near ones the most.
/// In trials, less left suggestions unsteady and more gained little.
const WIDTH: f64 = 1.0;

/// Height at `at` of the parabola that fits the points around it best.
fn smoothed(x: &[f64], y: &[f64], at: f64) -> f64 {
    const FEWEST: usize = 6;
    let mut distances: Vec<f64> = x.iter().map(|x| (x - at).abs()).collect();
    distances.sort_by(f64::total_cmp);
    // Reaches further where points are sparse.
    let width = distances.get(FEWEST - 1).or(distances.last()).map_or(WIDTH, |d| d.max(WIDTH)) * 1.0001;
    // Weighted sums of the powers of the distance, and of those times y.
    let (mut powers, mut right) = ([0.0; 5], [0.0; 3]);
    for (x, y) in x.iter().zip(y) {
        let d = x - at;
        let weight = (1.0 - (d.abs() / width).powi(3)).max(0.0).powi(3);
        (0..5).for_each(|k| powers[k] += weight * d.powi(k as i32));
        (0..3).for_each(|k| right[k] += weight * d.powi(k as i32) * y);
    }
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let [a, b, c, d, e] = powers;
    let whole = det([[a, b, c], [b, c, d], [c, d, e]]);
    // Too few points for a parabola: use the point itself.
    if x.len() < FEWEST || whole.abs() < 1e-12 {
        let nearest = (0..x.len()).min_by(|&i, &j| (x[i] - at).abs().total_cmp(&(x[j] - at).abs()));
        return nearest.map_or(f64::NAN, |i| y[i]);
    }
    det([[right[0], b, c], [right[1], c, d], [right[2], d, e]]) / whole
}
