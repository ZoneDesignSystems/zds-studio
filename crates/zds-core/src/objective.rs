//! What makes a zoning good. Lower scores are better.
//!
//! Every objective here depends on a zone only through sums over its units, so
//! moving a unit changes a score in constant time, whatever the zone's size.
//! Moves between zones are the exception. They are like borders, but between
//! any two units, so they are kept as a graph of their own.

use crate::{error::{Error, input}, flows::Flow, gpu::Table, graph::Graph};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    EqualityAbsolute,
    EqualitySquared,
    Homogeneity,
    Deviance,
    ChiSquare,
    /// Moves between zones, which are in `ties`. If `expected`, those inside
    /// that the totals of the zone would give by chance count as well.
    Moves { expected: bool },
}

/// One or more goals and how much each counts.
#[derive(Debug, Clone)]
pub struct Objective {
    parts: Vec<Part>,
    /// Shares that add up to 1.
    weights: Vec<f64>,
    units: usize,
    width: usize,
    /// The parts' sums side by side, one row per unit.
    unit_sums: Vec<f64>,
    /// Shares of all moves between each two units, for the parts that need them.
    ties: Vec<(usize, Graph)>,
}

#[derive(Debug, Clone)]
struct Part {
    kind: Kind,
    /// Number of sums kept per unit and per zone.
    width: usize,
    target: f64,
}

impl Objective {
    fn single(kind: Kind, width: usize, unit_sums: Vec<f64>, target: f64) -> Self {
        let parts = vec![Part { kind, width, target }];
        Self { parts, weights: vec![1.0], units: unit_sums.len() / width, width, unit_sums, ties: vec![] }
    }

    /// Combines objectives. Weights are relative: 2 and 1 mean the same as 200
    /// and 100. The search puts the parts on a common scale before weighing them.
    pub fn weighted(goals: Vec<(Objective, f64)>) -> Result<Self, Error> {
        let Some(units) = goals.first().map(|g| g.0.units) else { return input("choose at least one criterion") };
        let total: f64 = goals.iter().map(|g| g.1).sum();
        if goals.iter().any(|g| !(g.1.is_finite() && g.1 >= 0.0)) || !(total.is_finite() && total > 0.0) {
            return input("weights must be zero or more, and at least one must be above zero");
        }
        if goals.iter().any(|g| g.0.units != units) {
            return input("the criteria have different numbers of units");
        }
        let width = goals.iter().map(|g| g.0.width).sum();
        let mut unit_sums = Vec::with_capacity(units * width);
        for unit in 0..units as u32 {
            goals.iter().for_each(|g| unit_sums.extend_from_slice(g.0.unit(unit)));
        }
        let weights = goals.iter().flat_map(|(o, w)| o.weights.iter().map(move |v| v * w / total)).collect();
        let (mut parts, mut ties) = (Vec::new(), Vec::new());
        for (goal, _) in goals {
            ties.extend(goal.ties.into_iter().map(|(part, graph)| (parts.len() + part, graph)));
            parts.extend(goal.parts);
        }
        Ok(Self { parts, weights, units, width, unit_sums, ties })
    }

    /// Total absolute difference between each zone's size and the mean size.
    pub fn equality_absolute(size: &[f64], zones: usize) -> Result<Self, Error> {
        Self::equality(Kind::EqualityAbsolute, size, zones)
    }

    /// Total squared difference between each zone's size and the mean size.
    pub fn equality_squared(size: &[f64], zones: usize) -> Result<Self, Error> {
        Self::equality(Kind::EqualitySquared, size, zones)
    }

    fn equality(kind: Kind, size: &[f64], zones: usize) -> Result<Self, Error> {
        if size.iter().any(|&v| v < 0.0) {
            return input("sizes cannot be negative");
        }
        let target = size.iter().sum::<f64>() / zones as f64;
        Ok(Self::single(kind, 1, size.to_vec(), target))
    }

    /// Within-zone sum of squares over one or more variables, each standardised
    /// so that all count equally.
    pub fn homogeneity(variables: &[Vec<f64>]) -> Result<Self, Error> {
        if variables.is_empty() {
            return input("homogeneity needs at least one variable");
        }
        let units = variables[0].len();
        let width = 1 + 2 * variables.len();
        let mut unit_sums = vec![1.0; units * width];
        for (v, values) in variables.iter().enumerate() {
            let mean = values.iter().sum::<f64>() / units as f64;
            let sd = (values.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / units as f64).sqrt();
            if sd == 0.0 {
                return input("a homogeneity variable has the same value everywhere");
            }
            for (unit, x) in values.iter().enumerate() {
                let z = (x - mean) / sd;
                unit_sums[unit * width + 1 + 2 * v] = z;
                unit_sums[unit * width + 2 + 2 * v] = z * z;
            }
        }
        Ok(Self::single(Kind::Homogeneity, width, unit_sums, 0.0))
    }

    /// Poisson deviance of a model with one rate per zone.
    pub fn deviance(cases: &[f64], population: &[f64]) -> Result<Self, Error> {
        Self::counts(Kind::Deviance, cases, population, |o, b| if o > 0.0 { o * (o / b).ln() } else { 0.0 })
    }

    /// Pearson chi-square of a model with one rate per zone.
    pub fn chi_square(cases: &[f64], population: &[f64]) -> Result<Self, Error> {
        Self::counts(Kind::ChiSquare, cases, population, |o, b| if o > 0.0 { o * o / b } else { 0.0 })
    }

    fn counts(kind: Kind, cases: &[f64], population: &[f64], term: fn(f64, f64) -> f64) -> Result<Self, Error> {
        let mut unit_sums = Vec::with_capacity(cases.len() * 3);
        for (&o, &b) in cases.iter().zip(population) {
            if o < 0.0 || b < 0.0 {
                return input("cases and population cannot be negative");
            }
            if o > 0.0 && b == 0.0 {
                return input("a unit has cases but no population");
            }
            unit_sums.extend([o, b, term(o, b)]);
        }
        Ok(Self::single(kind, 3, unit_sums, 0.0))
    }

    /// Moves from one zone to another, as a share of all moves between units.
    /// Zones of any size are treated alike, so one that takes nearly everything
    /// is best. If `expected`, the score is 1 less the modularity (Leicht and
    /// Newman 2008): the share of moves inside zones, less the share expected
    /// there if everyone moved from and to the same units but at random.
    pub fn moves(units: usize, flows: &[Flow], expected: bool) -> Result<Self, Error> {
        let between = || flows.iter().filter(|(a, b, _)| a != b);
        let all: f64 = between().map(|f| f.2).sum();
        if between().any(|f| f.2 < 0.0) {
            return input("flows cannot be negative");
        }
        if all <= 0.0 {
            return input("nobody moved between areas, so flows cannot guide the zones");
        }
        let mut unit_sums = vec![0.0; 2 * units];
        for &(a, b, movers) in between() {
            unit_sums[2 * a as usize] += movers / all;
            unit_sums[2 * b as usize + 1] += movers / all;
        }
        let ties = Graph::from_edges(units, between().map(|&(a, b, movers)| (a, b, movers / all)));
        Ok(Self { ties: vec![(0, ties)], ..Self::single(Kind::Moves { expected }, 2, unit_sums, 0.0) })
    }

    /// One of several goals by itself.
    pub(crate) fn only(&self, part: usize) -> Self {
        let first: usize = self.parts[..part].iter().map(|p| p.width).sum();
        let own = self.parts[part].clone();
        let unit_sums = self.unit_sums.chunks(self.width).flat_map(|row| &row[first..first + own.width]).copied().collect();
        let ties = self.ties.iter().filter(|t| t.0 == part).map(|t| (0, t.1.clone())).collect();
        Self { width: own.width, parts: vec![own], weights: vec![1.0], units: self.units, unit_sums, ties }
    }

    pub(crate) fn ties(&self) -> &[(usize, Graph)] {
        &self.ties
    }

    /// The sums that searching on a graphics card needs, for the goals it can
    /// do: one variable kept similar, or Poisson rates.
    pub(crate) fn table(&self) -> Option<Table> {
        let [Part { kind, width: 3, .. }] = self.parts.as_slice() else { return None };
        let rows = self.unit_sums.chunks(3);
        match kind {
            Kind::Homogeneity => Some(Table::new(&rows.map(|r| [r[0], r[1]]).collect::<Vec<_>>(), false)),
            Kind::Deviance => {
                // Expected cases in place of population, so both have one scale.
                let (cases, population) = rows.clone().fold((0.0, 0.0), |t, r| (t.0 + r[0], t.1 + r[1]));
                let rate = if population > 0.0 { cases / population } else { 0.0 };
                Some(Table::new(&rows.map(|r| [r[1] * rate, r[0]]).collect::<Vec<_>>(), true))
            }
            _ => None,
        }
    }

    pub fn units(&self) -> usize {
        self.units
    }

    /// Share of each part, adding up to 1.
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    pub(crate) fn width(&self) -> usize {
        self.width
    }

    pub(crate) fn unit(&self, unit: u32) -> &[f64] {
        &self.unit_sums[unit as usize * self.width..][..self.width]
    }

    /// Scores of a zone holding `sums`, plus `sign` times the sums in `change`,
    /// each multiplied by its entry in `scales` and added up.
    pub(crate) fn zone(&self, sums: &[f64], change: &[f64], sign: f64, scales: &[f64]) -> f64 {
        let mut start = 0;
        let mut total = 0.0;
        for (part, scale) in self.parts.iter().zip(scales) {
            let range = start..start + part.width;
            total += scale * part.zone(&sums[range.clone()], &change[range], sign);
            start += part.width;
        }
        total
    }

    /// The least that a zone with these sums can score after taking in more
    /// units. For most goals a zone only gets worse as it grows.
    pub(crate) fn least(&self, sums: &[f64], scales: &[f64]) -> f64 {
        let mut start = 0;
        let mut total = 0.0;
        for (part, scale) in self.parts.iter().zip(scales) {
            total += scale * part.least(&sums[start..start + part.width]);
            start += part.width;
        }
        total
    }

    /// Orders of the units, given their sums, in which the best zones would be
    /// unbroken stretches if they need not be contiguous: by value for each
    /// variable and by rate. With each comes the position of its first sum.
    pub(crate) fn orders(&self, unit_sums: &[f64]) -> Vec<(usize, Vec<usize>)> {
        let mut orders = Vec::new();
        let mut start = 0;
        for part in &self.parts {
            let mut sorted = |first: usize, key: &dyn Fn(&[f64]) -> f64| {
                let keys: Vec<f64> = unit_sums.chunks(self.width).map(|row| key(&row[start..])).collect();
                let mut order: Vec<usize> = (0..keys.len()).collect();
                order.sort_by(|&a, &b| keys[a].total_cmp(&keys[b]));
                orders.push((start + first, order));
            };
            match part.kind {
                Kind::EqualityAbsolute | Kind::EqualitySquared | Kind::Moves { .. } => {}
                Kind::Homogeneity => (0..part.width / 2).for_each(|v| sorted(1 + 2 * v, &|row| row[1 + 2 * v])),
                Kind::Deviance | Kind::ChiSquare => sorted(0, &|row| if row[1] > 0.0 { row[0] / row[1] } else { 0.0 }),
            }
            start += part.width;
        }
        orders
    }

    /// For 1 to `zones` zones, a score that no division of the chosen units into
    /// that many can be below. Contiguity and the fewest units are left out of
    /// account, and each goal and variable is taken by itself.
    pub(crate) fn floors(&self, unit_sums: &[f64], chosen: u64, orders: &[(usize, Vec<usize>)], zones: usize, scales: &[f64]) -> Vec<f64> {
        let mut floors = vec![0.0; zones];
        let mut orders = orders.iter();
        let mut start = 0;
        for (part, scale) in self.parts.iter().zip(scales) {
            match part.kind {
                Kind::Moves { .. } => {}
                Kind::EqualityAbsolute | Kind::EqualitySquared => {
                    let rows = unit_sums.chunks(self.width).enumerate();
                    let size: f64 = rows.filter(|(u, _)| chosen >> u & 1 == 1).map(|(_, row)| row[start]).sum();
                    for (count, floor) in (1..).map(f64::from).zip(&mut floors) {
                        let gap = (size - count * part.target).abs();
                        *floor += scale * if part.kind == Kind::EqualityAbsolute { gap } else { gap * gap / count };
                    }
                }
                Kind::Homogeneity | Kind::Deviance | Kind::ChiSquare => {
                    let variables = if part.kind == Kind::Homogeneity { part.width / 2 } else { 1 };
                    for (first, order) in orders.by_ref().take(variables) {
                        // Sums over the first units of the order.
                        let mut sums = vec![[0.0; 3]];
                        for &u in order.iter().filter(|&u| chosen >> u & 1 == 1) {
                            let row = &unit_sums[u * self.width..][..self.width];
                            let [a, b, c] = sums[sums.len() - 1];
                            sums.push(match part.kind {
                                Kind::Homogeneity => [a + row[start], b + row[*first], c + row[first + 1]],
                                _ => [a + row[*first], b + row[first + 1], c + row[first + 2]],
                            });
                        }
                        let one = Part { kind: part.kind, width: 3, target: 0.0 };
                        let stretch = |from: usize, to: usize| one.least(&[0, 1, 2].map(|i| sums[to][i] - sums[from][i]));
                        let count = sums.len() - 1;
                        let mut costs: Vec<f64> = (0..=count).map(|to| if to == 0 { 0.0 } else { stretch(0, to) }).collect();
                        floors[0] += scale * costs[count];
                        for floor in &mut floors[1..] {
                            // From the end, so that shorter stretches are still those of one zone fewer.
                            for to in (1..=count).rev() {
                                costs[to] = (0..to).map(|from| costs[from] + stretch(from, to)).fold(costs[to], f64::min);
                            }
                            *floor += scale * costs[count];
                        }
                    }
                }
            }
            start += part.width;
        }
        // Rounding must not make a floor too high.
        floors.into_iter().map(|f| f - 1e-12 - f.abs() * 1e-12).collect()
    }

    /// Score of each part, given the sums of every zone in turn. Moves between
    /// zones are not in there.
    pub(crate) fn scores(&self, sums: &[f64]) -> Vec<f64> {
        let nothing = vec![0.0; self.width];
        let mut scores = vec![0.0; self.parts.len()];
        for zone in sums.chunks(self.width) {
            let mut start = 0;
            for (part, score) in self.parts.iter().zip(&mut scores) {
                let range = start..start + part.width;
                *score += part.zone(&zone[range.clone()], &nothing[range], 1.0);
                start += part.width;
            }
        }
        scores
    }

    /// Score of each part with every unit in one zone: all there is to explain.
    pub fn one_zone(&self) -> Vec<f64> {
        let mut sums = vec![0.0; self.width];
        for row in self.unit_sums.chunks(self.width) {
            sums.iter_mut().zip(row).for_each(|(s, v)| *s += v);
        }
        self.scores(&sums)
    }
}

impl Part {
    /// See [`Objective::least`].
    fn least(&self, sums: &[f64]) -> f64 {
        match self.kind {
            // Sizes are never negative, so what is too large stays too large.
            Kind::EqualityAbsolute => (sums[0] - self.target).max(0.0),
            Kind::EqualitySquared => (sums[0] - self.target).max(0.0).powi(2),
            // Chi-square can fall as a zone's rate changes, but not below what
            // the most favourable rate would give.
            Kind::ChiSquare => (2.0 * ((sums[2] * sums[1]).sqrt() - sums[0])).max(0.0),
            Kind::Homogeneity | Kind::Deviance | Kind::Moves { .. } => self.zone(sums, sums, 0.0),
        }
    }

    fn zone(&self, sums: &[f64], change: &[f64], sign: f64) -> f64 {
        let s = |i: usize| sums[i] + sign * change[i];
        match self.kind {
            Kind::EqualityAbsolute => (s(0) - self.target).abs(),
            Kind::EqualitySquared => (s(0) - self.target).powi(2),
            Kind::Homogeneity => {
                (0..self.width / 2).map(|v| (s(2 + 2 * v) - s(1 + 2 * v).powi(2) / s(0)).max(0.0)).sum()
            }
            Kind::Deviance if s(0) > 0.0 => (2.0 * (s(2) - s(0) * (s(0) / s(1)).ln())).max(0.0),
            Kind::ChiSquare if s(0) > 0.0 => (s(2) * s(1) / s(0) - s(0)).max(0.0),
            Kind::Deviance | Kind::ChiSquare => 0.0,
            Kind::Moves { expected } => if expected { s(0) * s(1) } else { 0.0 },
        }
    }
}
