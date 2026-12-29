//! The doubly constrained spatial interaction model (Wilson 1970):
//!
//! `movers(i, j) = A(i) O(i) B(j) D(j) f(d(i, j))`
//!
//! `O` and `D` are all movers out of and into each place, `A` and `B` balance
//! the model so that it keeps those totals, and `f` falls with distance. Its
//! decay, beta, is the one for which people move as far on average as they
//! really did. For the power decay the most likely beta can be had instead: it
//! gives the right mean of the logarithm of distance, which is where the
//! derivative of the Poisson likelihood by beta is 0. The method is that of ASPIC and SPAINT by John Stillwell (1983),
//! written anew from its formulas. ASPIC also adds 0.5 to every flow and stops
//! at rough agreement; docs/methods.md says why this does not.

use crate::{
    error::{Error, input},
    flows::Flow,
    indicators::Ground,
    migration::Migration,
    project::Project,
    search::Control,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Work and memory grow with the square of the number of places.
pub const MOST_PLACES: usize = 4000;
/// Rounds of balancing after which a model counts as not settled.
const MOST_ROUNDS: usize = 20_000;

/// How movement falls with distance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decay {
    /// distance^-beta
    Power,
    /// exp(-beta × distance)
    Exponential,
}

impl Decay {
    pub fn weight(self, distance: f64, beta: f64) -> f64 {
        match self {
            Decay::Power => distance.powf(-beta),
            Decay::Exponential => (-beta * distance).exp(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub decay: Decay,
    /// Whether moves inside places are modelled too.
    pub inside: bool,
    /// Take the statistically most likely beta, and not the one that gives the
    /// mean distance, as in ASPIC. They differ for the power decay only.
    #[serde(default)]
    pub likely: bool,
}

/// A model fitted to flows between places.
#[derive(Debug, Clone, Serialize)]
pub struct Model {
    pub spec: ModelSpec,
    pub beta: f64,
    /// Balancing factors, for distances in the unit of the map. They are scaled
    /// so that the average of `b` over all movers is 1.
    pub a: Vec<f64>,
    pub b: Vec<f64>,
    pub movers: f64,
    /// Mean distance moved, in the data and in the model.
    pub observed_distance: f64,
    pub predicted_distance: f64,
    /// Largest share by which the model misses the movers out of a place.
    pub worst_total: f64,
    /// Share of the differences between flows that the model explains.
    pub r_squared: f64,
    /// Percentage of movers who would have to move elsewhere for the model to be right.
    pub dissimilarity: f64,
    pub distance_unit: &'static str,
    /// Tables with a row for each origin.
    #[serde(skip)]
    pub observed: Vec<f64>,
    #[serde(skip)]
    pub predicted: Vec<f64>,
    #[serde(skip)]
    pub distance: Vec<f64>,
}

/// Works out the balancing factors, starting from those in `b`, until none
/// changes by more than `tolerance`. Gives the rounds needed, or `None` if they
/// did not settle in `most`. `weights` must be the same in both directions.
pub fn balance(weights: &[f64], out: &[f64], into: &[f64], a: &mut [f64], b: &mut [f64], tolerance: f64, most: usize) -> Option<usize> {
    let n = out.len();
    // A place that nobody can reach or leave gets 0, and so no movers.
    let update = |factors: &mut [f64], others: &[f64], totals: &[f64]| -> f64 {
        let masses: Vec<f64> = others.iter().zip(totals).map(|(f, t)| f * t).collect();
        let row = |(old, weights): (&mut f64, &[f64])| {
            let sum: f64 = weights.iter().zip(&masses).map(|(w, m)| w * m).sum();
            let new = if sum > 0.0 { 1.0 / sum } else { 0.0 };
            let change = if *old == new { 0.0 } else { ((*old - new) / *old).abs() };
            *old = new;
            change
        };
        factors.par_iter_mut().zip(weights.par_chunks(n)).with_min_len(1 + 20_000 / n).map(row).reduce(|| 0.0, f64::max)
    };
    for round in 1..=most {
        let change = update(a, b, into).max(update(b, a, out));
        // The first change is from a guess, and says nothing.
        if round > 1 && change <= tolerance {
            return Some(round);
        }
    }
    None
}

/// Fits the model to a table of movers and one of distances, both with a row
/// for each origin. Distances must be the same in both directions.
pub fn fit(observed: Vec<f64>, distance: Vec<f64>, places: usize, spec: ModelSpec, control: &Control) -> Result<Model, Error> {
    let n = places;
    assert!(observed.len() == n * n && distance.len() == n * n, "tables must be square");
    if n < 3 {
        return input("the distance model needs at least three areas or zones");
    }
    let used = |k: usize| spec.inside || k / n != k % n;
    let mut observed = observed;
    observed.iter_mut().enumerate().filter(|(k, _)| !used(*k)).for_each(|(_, v)| *v = 0.0);
    let out: Vec<f64> = observed.chunks(n).map(|row| row.iter().sum()).collect();
    let into: Vec<f64> = (0..n).map(|j| (0..n).map(|i| observed[i * n + j]).sum()).collect();
    let movers: f64 = out.iter().sum();
    if movers <= 0.0 {
        return input("nobody moved, so there is nothing to model");
    }
    if (0..n * n).any(|k| used(k) && distance[k] <= 0.0) {
        return input("two areas or zones have the same centre, so the distance between them is 0 and cannot be used");
    }
    let mean = |table: &[f64]| table.iter().zip(&distance).map(|(v, d)| v * d).sum::<f64>() / table.iter().sum::<f64>();
    let goal = mean(&observed);

    // Distances as a share of the mean keep the numbers near 1. Beta of the
    // power model is the same for any unit; the other is turned back below.
    let near: Vec<f64> = distance.iter().map(|d| d / goal).collect();
    let (mut a, mut b) = (vec![1.0; n], vec![1.0; n]);
    let mut weights = vec![0.0; n * n];
    let mut predicted = vec![0.0; n * n];
    // What the model must get right: the mean distance, or its mean logarithm.
    let by_logs = spec.likely && spec.decay == Decay::Power;
    let logs: Vec<f64> = if by_logs { (0..n * n).map(|k| if used(k) { near[k].ln() } else { 0.0 }).collect() } else { vec![] };
    let mean_log = |table: &[f64]| table.iter().zip(&logs).map(|(v, l)| v * l).sum::<f64>() / table.iter().sum::<f64>();
    let log_goal = if by_logs { mean_log(&observed) } else { 0.0 };
    let mut run = |beta: f64, a: &mut Vec<f64>, b: &mut Vec<f64>| -> Result<(f64, bool), Error> {
        if control.is_cancelled() {
            return Err(Error::Cancelled);
        }
        weights.par_iter_mut().enumerate().for_each(|(k, w)| *w = if used(k) { spec.decay.weight(near[k], beta) } else { 0.0 });
        // In parts, so that a slow one can be cancelled.
        let mut settled = false;
        for _ in 0..MOST_ROUNDS / 100 {
            settled = balance(&weights, &out, &into, a, b, 1e-10, 100).is_some();
            if settled {
                break;
            }
            if control.is_cancelled() {
                return Err(Error::Cancelled);
            }
        }
        predicted.par_iter_mut().enumerate().for_each(|(k, p)| {
            let (i, j) = (k / n, k % n);
            *p = a[i] * out[i] * weights[k] * b[j] * into[j];
        });
        let gap = if by_logs { mean_log(&predicted) - log_goal } else { mean(&predicted) / goal - 1.0 };
        Ok((gap, settled))
    };

    // People move less far the larger beta is, so the place where the gap is 0
    // can be closed in on from both sides.
    let (mut below, mut above): (Option<f64>, Option<f64>) = (None, None);
    let (mut beta, mut last) = (1.0, None::<(f64, f64)>);
    let (mut gap, mut settled) = run(beta, &mut a, &mut b)?;
    for _ in 0..100 {
        if last.is_some() && gap.abs() <= 1e-9 {
            break;
        }
        if gap > 0.0 { below = Some(beta) } else { above = Some(beta) }
        let step = match last {
            Some((old, old_gap)) if gap != old_gap => -gap * (beta - old) / (gap - old_gap),
            _ => 0.1 * gap.signum(),
        };
        let mut next = beta + step.clamp(-2.0, 2.0);
        if let (Some(low), Some(high)) = (below, above)
            && !(low < next && next < high)
        {
            next = (low + high) / 2.0;
        }
        if next == beta {
            break;
        }
        last = Some((beta, gap));
        (gap, settled) = run(next, &mut a, &mut b)?;
        // Some tables allow only one set of flows, whatever beta is.
        if let Some((old, old_gap)) = last
            && (gap - old_gap).abs() < 1e-10 * (next - old).abs()
        {
            return input("these flows do not tell how movement depends on distance, since their totals already decide them");
        }
        beta = next;
    }
    if !settled || gap.abs() > 1e-6 {
        return input("the distance model did not settle for these flows; try the other kind of decay, or larger zones");
    }

    let worst_total = predicted.chunks(n).zip(&out).filter(|(_, o)| **o > 0.0).map(|(row, o)| (row.iter().sum::<f64>() / o - 1.0).abs()).fold(0.0, f64::max);
    let pairs = if spec.inside { n * n } else { n * (n - 1) } as f64;
    let (mut both, mut seen, mut made, mut apart) = (0.0, 0.0, 0.0, 0.0);
    let average = movers / pairs;
    for (k, (o, p)) in observed.iter().zip(&predicted).enumerate().filter(|(k, _)| used(*k)) {
        debug_assert!(used(k));
        both += (o - average) * (p - average);
        seen += (o - average).powi(2);
        made += (p - average).powi(2);
        apart += (o - p).abs();
    }
    let predicted_distance = mean(&predicted);
    // Undo the change of unit, and give b an average of 1.
    let scale = b.iter().zip(&into).map(|(b, d)| b * d).sum::<f64>() / movers;
    let unit = if spec.decay == Decay::Power { goal.powf(beta) } else { 1.0 };
    b.iter_mut().for_each(|b| *b /= scale);
    a.iter_mut().for_each(|a| *a *= scale * unit);
    let beta = if spec.decay == Decay::Power { beta } else { beta / goal };
    Ok(Model {
        spec,
        beta,
        a,
        b,
        movers,
        observed_distance: goal,
        predicted_distance,
        worst_total,
        r_squared: both * both / (seen * made),
        dissimilarity: 50.0 * apart / movers,
        distance_unit: "",
        observed,
        predicted,
        distance,
    })
}

/// Average distance over all pairs of areas of two places, as a table. Inside a
/// place, the distance inside each of its areas counts too.
fn distances(ground: &Ground, zone_of: &[u32], places: usize) -> Vec<f64> {
    let mut members = vec![vec![]; places];
    zone_of.iter().zip(0u32..).for_each(|(&z, a)| members[z as usize].push(a));
    let mut table = vec![0.0; places * places];
    table.par_chunks_mut(places).enumerate().for_each(|(i, row)| {
        // The other half is the same.
        for (j, cell) in row.iter_mut().enumerate().skip(i) {
            let sum: f64 = members[i].iter().map(|&a| members[j].iter().map(|&b| ground.distance(a, b)).sum::<f64>()).sum();
            *cell = sum / (members[i].len() * members[j].len()) as f64;
        }
    });
    for i in 0..places {
        for j in 0..i {
            table[i * places + j] = table[j * places + i];
        }
    }
    table
}

impl Model {
    /// Pairs of places with the most movers beyond the model, and with the most
    /// below it: origin, destination, movers, and movers in the model.
    pub fn gaps(&self, most: usize) -> [Vec<(u32, u32, f64, f64)>; 2] {
        let n = self.a.len();
        let gap = |k: usize| self.observed[k] - self.predicted[k];
        let mut order: Vec<usize> = (0..n * n).filter(|&k| gap(k) != 0.0).collect();
        order.sort_by(|&a, &b| gap(b).total_cmp(&gap(a)));
        let row = |&k: &usize| ((k / n) as u32, (k % n) as u32, self.observed[k], self.predicted[k]);
        [
            order.iter().take_while(|&&k| gap(k) > 0.0).take(most).map(row).collect(),
            order.iter().rev().take_while(|&&k| gap(k) < 0.0).take(most).map(row).collect(),
        ]
    }
}

/// Fits the model to zones, from the flows between their areas.
pub(crate) fn fit_zones(flows: &[Flow], ground: &Ground, zone_of: &[u32], zones: usize, spec: ModelSpec, control: &Control) -> Result<Model, Error> {
    let mut observed = vec![0.0; zones * zones];
    for &(a, b, movers) in flows {
        observed[zone_of[a as usize] as usize * zones + zone_of[b as usize] as usize] += movers;
    }
    Ok(Model { distance_unit: ground.distance_unit, ..fit(observed, distances(ground, zone_of, zones), zones, spec, control)? })
}

impl Project {
    /// Fits the model to flows between areas or zones.
    pub fn interaction(&self, found: &Migration, spec: ModelSpec, control: &Control) -> Result<Model, Error> {
        let n = found.names.len();
        if n > MOST_PLACES {
            return input(format!("the distance model takes up to {MOST_PLACES} areas or zones, and there are {n}; use the zones of a run"));
        }
        if spec.inside && found.of_areas() && found.inside_areas == 0 {
            return input("these flows have no moves inside areas, so those cannot be modelled");
        }
        let mut observed = vec![0.0; n * n];
        for &(a, b, movers) in &found.flows {
            observed[a as usize * n + b as usize] = movers;
        }
        found.inside().into_iter().enumerate().for_each(|(i, movers)| observed[i * n + i] = movers);
        let ground = Ground::new(&self.layer()?)?;
        let distance = distances(&ground, &found.zone_of, n);
        Ok(Model { distance_unit: ground.distance_unit, ..fit(observed, distance, n, spec, control)? })
    }

    /// Saves every pair of places with its movers in the data and in the model.
    pub fn export_predicted(&self, found: &Migration, model: &Model, path: &Path) -> Result<(), Error> {
        let n = found.names.len();
        let rows = (0..n * n).filter(|k| model.spec.inside || k / n != k % n).map(|k| {
            let (o, p) = (model.observed[k], model.predicted[k]);
            [found.names[k / n].clone(), found.names[k % n].clone(), o.to_string(), p.to_string(), (o - p).to_string(), model.distance[k].to_string()]
        });
        self.write_table(path, ["origin", "destination", "movers", "predicted", "residual", "distance"], rows)
    }

    /// Saves the settings and fit of a model, and the factors of each place.
    pub fn export_model(&self, found: &Migration, model: &Model, path: &Path) -> Result<(), Error> {
        let decay = match model.spec.decay {
            Decay::Power => "power",
            Decay::Exponential => "exponential",
        };
        let whole = [
            ("flows", found.wanted.flows.clone()),
            ("decay", decay.into()),
            ("moves inside", if model.spec.inside { "yes" } else { "no" }.into()),
            ("beta chosen as", if model.spec.likely && model.spec.decay == Decay::Power { "most likely" } else { "giving the mean distance" }.into()),
            ("beta", model.beta.to_string()),
            ("R squared", model.r_squared.to_string()),
            ("index of dissimilarity", model.dissimilarity.to_string()),
            ("movers", model.movers.to_string()),
            ("mean distance", model.observed_distance.to_string()),
            ("mean distance in the model", model.predicted_distance.to_string()),
            ("distance unit", model.distance_unit.into()),
            ("version", env!("CARGO_PKG_VERSION").into()),
        ];
        let whole = whole.into_iter().map(|(what, value)| [what.to_owned(), String::new(), value]);
        let factors = |what: &'static str, values: &'_ [f64]| found.names.iter().zip(values).map(move |(name, v)| [what.to_owned(), name.clone(), v.to_string()]).collect::<Vec<_>>();
        self.write_table(path, ["what", "place", "value"], whole.chain(factors("origin factor A", &model.a)).chain(factors("destination factor B", &model.b)))
    }
}
