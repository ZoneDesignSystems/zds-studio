//! Solving small groups of neighbouring zones exactly.
//!
//! Moving one unit at a time stops at zonings that only several moves together
//! could improve. For a few neighbouring zones with a couple of dozen units in
//! all, every way to divide their units can be considered, so the best division
//! is known and not only hoped for.
//!
//! Zones are built one at a time. Each holds the first unit that is still free,
//! so every division is met once and none has to be remembered to avoid meeting
//! it again. A branch is dropped when even the least that its zones can cost is
//! no better than the best division so far. What is known about the units left
//! over is kept, since many branches leave the same ones.

use crate::{graph::Graph, objective::Objective, partition::Partition, search::{Control, Typical}, zonings::Units};
use std::collections::{HashMap, HashSet, VecDeque};

/// Most units in a group.
const LARGEST: usize = 24;
/// Steps after which a group is given up, and after which all of them are.
/// Counting steps and not time gives the same zones on every computer.
const GROUP_STEPS: u64 = 50_000;
const ALL_STEPS: u64 = 80_000_000;

fn each(mut units: Units) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let next = (units != 0).then(|| units.trailing_zeros() as usize);
        units &= units.wrapping_sub(1);
        next
    })
}

/// Improves the zoning group by group until no group can be improved, or the
/// steps are used up. Returns the number of groups improved.
pub(crate) fn improve_groups(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    fewest: usize,
    partition: &mut Partition,
    control: &Control,
) -> usize {
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); partition.zones()];
    for (unit, &z) in (0..).zip(partition.zone_of()) {
        members[z as usize].push(unit);
    }
    let mut waiting: VecDeque<u32> = (0..partition.zones() as u32).collect();
    let mut queued = vec![true; partition.zones()];
    // The best division depends on the units alone, so no group is tried twice.
    let mut tried: HashSet<Vec<u32>> = HashSet::new();
    let (mut steps, mut gains) = (0, 0);
    'zones: while let Some(first) = waiting.pop_front() {
        queued[first as usize] = false;
        let mut zones = vec![first];
        let mut units = members[first as usize].clone();
        // Two zones, then three, and so on while they are small enough.
        loop {
            if steps >= ALL_STEPS || control.is_cancelled() {
                break 'zones;
            }
            let near = zones_around(graph, partition, &units, &zones);
            let Some(&next) = near.iter().min_by_key(|&&z| (members[z as usize].len(), z)) else { break };
            if units.len() + members[next as usize].len() > LARGEST {
                break;
            }
            zones.push(next);
            units.extend(&members[next as usize]);
            units.sort_unstable();
            if !tried.insert(units.clone()) {
                continue;
            }
            let mut group = Group::new(graph, objective, typical, fewest, &units, GROUP_STEPS, control);
            let now = group.cost_of(zones.iter().map(|&z| {
                members[z as usize].iter().fold(0, |m, u| m | 1 << units.binary_search(u).expect("a unit of the group"))
            }));
            // Scaled scores are around 1; this ignores rounding noise.
            let better = group.divide(zones.len(), now - 1e-12);
            steps += group.steps;
            let Some(better) = better else { continue };
            for (&z, part) in zones.iter().zip(better) {
                members[z as usize] = each(part).map(|i| units[i]).collect();
            }
            // Only once every unit has its new zone are zones whole again.
            for &z in &zones {
                for &u in &members[z as usize] {
                    if partition.zone_of()[u as usize] != z {
                        partition.move_unit(u, z);
                    }
                }
            }
            gains += 1;
            for z in zones_around(graph, partition, &units, &[]) {
                if !std::mem::replace(&mut queued[z as usize], true) {
                    waiting.push_back(z);
                }
            }
            break;
        }
    }
    gains
}

/// Looks for a zoning of the whole map that costs less than `limit`. Also says
/// whether the search was complete, so that nothing better can exist.
#[allow(clippy::too_many_arguments)]
pub(crate) fn improve_whole(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    fewest: usize,
    zones: usize,
    limit: f64,
    steps: u64,
    control: &Control,
) -> (Option<Vec<Units>>, bool) {
    let units: Vec<u32> = (0..graph.len() as u32).collect();
    let mut group = Group::new(graph, objective, typical, fewest, &units, steps, control);
    let better = group.divide(zones, limit);
    (better, !group.spent())
}

/// Zones of these units and their neighbours, except those in `without`.
fn zones_around(graph: &Graph, partition: &Partition, units: &[u32], without: &[u32]) -> Vec<u32> {
    let near = units.iter().flat_map(|&u| graph.neighbours(u).iter().chain([&units[0]]));
    let mut zones: Vec<u32> = near.map(|&n| partition.zone_of()[n as usize]).filter(|z| !without.contains(z)).collect();
    zones.sort_unstable();
    zones.dedup();
    zones
}

/// What is known about dividing some units into some zones.
enum Known {
    /// The least cost, and the zone that holds the first unit then.
    Best(f64, Units),
    AtLeast(f64),
}

/// The units of a few zones, numbered from 0, and how they touch.
struct Group<'a> {
    objective: &'a Objective,
    typical: &'a Typical,
    fewest: u32,
    count: usize,
    width: usize,
    sums: Vec<f64>,
    nothing: Vec<f64>,
    near: Vec<Units>,
    /// Units that each has a border or moves with.
    held: Vec<Units>,
    /// Weighted border and moves between each two units.
    borders: Vec<f64>,
    orders: Vec<(usize, Vec<usize>)>,
    known: HashMap<(Units, usize), Known>,
    floors: HashMap<(Units, usize), f64>,
    steps: u64,
    /// Steps after which to give up, and what else may stop it.
    most: u64,
    control: &'a Control,
}

/// A zone being built.
#[derive(Clone, Copy)]
struct Growing {
    units: Units,
    /// Units that this zone may no longer take, since those zones are met elsewhere.
    barred: Units,
    /// Border with all other free units, and with those barred.
    border: f64,
    settled: f64,
}

impl<'a> Group<'a> {
    fn new(graph: &Graph, objective: &'a Objective, typical: &'a Typical, fewest: usize, units: &[u32], most: u64, control: &'a Control) -> Self {
        let (count, width) = (units.len(), objective.width());
        let mut near = vec![0; count];
        let mut borders = vec![0.0; count * count];
        for (i, &u) in units.iter().enumerate() {
            for (n, border) in graph.borders(u) {
                if let Ok(j) = units.binary_search(&n) {
                    near[i] |= 1 << j;
                    borders[i * count + j] = border * typical.border;
                }
            }
        }
        let mut held = near.clone();
        for (i, &u) in units.iter().enumerate() {
            for (n, tie) in typical.ties.iter().flat_map(|ties| ties.borders(u)) {
                if let Ok(j) = units.binary_search(&n) {
                    held[i] |= 1 << j;
                    borders[i * count + j] += tie;
                }
            }
        }
        let sums: Vec<f64> = units.iter().flat_map(|&u| objective.unit(u)).copied().collect();
        Self {
            orders: objective.orders(&sums),
            objective,
            typical,
            fewest: fewest.max(1) as u32,
            count,
            width,
            sums,
            nothing: vec![0.0; width],
            near,
            held,
            borders,
            known: HashMap::new(),
            floors: HashMap::new(),
            steps: 0,
            most,
            control,
        }
    }

    fn unit(&self, unit: usize) -> &[f64] {
        &self.sums[unit * self.width..][..self.width]
    }

    fn total(&self, units: Units) -> Vec<f64> {
        let mut total = vec![0.0; self.width];
        for u in each(units) {
            total.iter_mut().zip(self.unit(u)).for_each(|(t, v)| *t += v);
        }
        total
    }

    fn goals(&self, sums: &[f64]) -> f64 {
        self.objective.zone(sums, &self.nothing, 1.0, &self.typical.goals)
    }

    fn border(&self, unit: usize, with: Units) -> f64 {
        each(with & self.held[unit]).map(|n| self.borders[unit * self.count + n]).sum()
    }

    /// Cost of some zones, counting the border between each two once. Borders
    /// with the rest of the map are the same for every division.
    fn cost_of(&self, zones: impl Iterator<Item = Units>) -> f64 {
        let mut before = 0;
        zones
            .map(|zone| {
                let border: f64 = each(zone).map(|u| self.border(u, before)).sum();
                before |= zone;
                self.goals(&self.total(zone)) + border
            })
            .sum()
    }

    /// The best division into this many zones, if it costs less than `limit`.
    /// When the steps run out it is the best one found, which may be none.
    fn divide(&mut self, zones: usize, limit: f64) -> Option<Vec<Units>> {
        let mut left = Units::MAX >> (Units::BITS as usize - self.count);
        self.best(left, zones, limit)?;
        let mut parts = Vec::with_capacity(zones);
        for zones in (1..=zones).rev() {
            let Some(Known::Best(_, zone)) = self.known.get(&(left, zones)) else { unreachable!("every step is known") };
            parts.push(*zone);
            left &= !zone;
        }
        Some(parts)
    }

    fn spent(&self) -> bool {
        self.steps >= self.most || self.control.is_cancelled()
    }

    /// Least cost of dividing the units into this many zones, if below `limit`.
    fn best(&mut self, units: Units, zones: usize, limit: f64) -> Option<f64> {
        match self.known.get(&(units, zones)) {
            Some(&Known::Best(cost, _)) => return (cost < limit).then_some(cost),
            Some(&Known::AtLeast(cost)) if cost >= limit => return None,
            _ => {}
        }
        if !self.has_room(units, zones) || self.floor(units, zones) >= limit {
            return None;
        }
        if zones == 1 {
            let cost = self.goals(&self.total(units));
            self.known.insert((units, 1), Known::Best(cost, units));
            return (cost < limit).then_some(cost);
        }
        let first = units.trailing_zeros() as usize;
        let start = Growing { units: 1 << first, barred: 0, border: self.border(first, units), settled: 0.0 };
        let mut found = (limit, 0);
        let sums = self.unit(first).to_vec();
        self.grow(units, zones, start, &sums, &mut found);
        if found.1 != 0 {
            // Without the time to finish, only the whole group's result is of use.
            if self.spent() && units.count_ones() as usize != self.count {
                return None;
            }
            self.known.insert((units, zones), Known::Best(found.0, found.1));
            return Some(found.0);
        }
        if !self.spent() {
            self.known.insert((units, zones), Known::AtLeast(limit));
        }
        None
    }

    /// Tries the zone as it is, and then with each unit next to it added.
    fn grow(&mut self, units: Units, zones: usize, zone: Growing, sums: &[f64], found: &mut (f64, Units)) {
        self.steps += 1;
        let rest = units & !zone.units;
        let least = self.objective.least(sums, &self.typical.goals) + zone.settled;
        if self.spent() || least >= found.0 || rest.count_ones() < (zones as u32 - 1) * self.fewest {
            return;
        }
        if zone.units.count_ones() >= self.fewest {
            let own = self.goals(sums) + zone.border;
            if own < found.0
                && let Some(others) = self.best(rest, zones - 1, found.0 - own)
                && own + others < found.0
            {
                *found = (own + others, zone.units);
            }
        }
        let around = each(zone.units).fold(0, |m, u| m | self.near[u]) & rest & !zone.barred;
        let mut zone = zone;
        for u in each(around) {
            let (inner, barred) = (self.border(u, zone.units), self.border(u, zone.barred));
            let wider = Growing {
                units: zone.units | 1 << u,
                barred: zone.barred,
                border: zone.border + self.border(u, units) - 2.0 * inner,
                settled: zone.settled + barred,
            };
            let more: Vec<f64> = sums.iter().zip(self.unit(u)).map(|(s, v)| s + v).collect();
            self.grow(units, zones, wider, &more, found);
            zone.barred |= 1 << u;
            zone.settled += inner;
        }
    }

    /// Whether each separate piece can hold whole zones, and all together
    /// exactly this many.
    fn has_room(&self, units: Units, zones: usize) -> bool {
        let (mut left, mut pieces, mut most) = (units, 0, 0);
        while left != 0 {
            let mut piece = left & left.wrapping_neg();
            let mut edge = piece;
            while edge != 0 {
                edge = each(edge).fold(0, |m, u| m | self.near[u]) & units & !piece;
                piece |= edge;
            }
            pieces += 1;
            if piece.count_ones() < self.fewest {
                return false;
            }
            most += (piece.count_ones() / self.fewest) as usize;
            left &= !piece;
        }
        pieces <= zones && zones <= most
    }

    /// A cost that no division into this many zones can be below.
    fn floor(&mut self, units: Units, zones: usize) -> f64 {
        if let Some(&floor) = self.floors.get(&(units, zones)) {
            return floor;
        }
        let count = units.count_ones() as usize;
        self.steps += (count * count * zones * self.orders.len()) as u64 / 32;
        let floors = self.objective.floors(&self.sums, units, &self.orders, zones, &self.typical.goals);
        for (zones, floor) in (1..).zip(floors) {
            self.floors.insert((units, zones), floor);
        }
        self.floors[&(units, zones)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Settings, design};

    /// Every division of the units, by brute force.
    fn least_cost(group: &Group, zones: usize) -> f64 {
        fn go(group: &Group, unit: usize, parts: &mut Vec<Units>, zones: usize, least: &mut f64) {
            if unit == group.count {
                let whole = |&p: &Units| p.count_ones() >= group.fewest && group.has_room(p, 1);
                if parts.len() == zones && parts.iter().all(whole) {
                    *least = least.min(group.cost_of(parts.iter().copied()));
                }
                return;
            }
            for i in 0..parts.len() {
                parts[i] |= 1 << unit;
                go(group, unit + 1, parts, zones, least);
                parts[i] &= !(1 << unit);
            }
            if parts.len() < zones {
                parts.push(1 << unit);
                go(group, unit + 1, parts, zones, least);
                parts.pop();
            }
        }
        let mut least = f64::INFINITY;
        go(group, 0, &mut Vec::new(), zones, &mut least);
        least
    }

    fn value(unit: usize, salt: usize) -> f64 {
        ((unit + 1) * (salt * 7919 + 104_729) % 1009) as f64
    }

    fn objectives(units: usize, zones: usize, salt: usize) -> Vec<Objective> {
        let field = |k: usize| (0..units).map(|u| value(u, salt + k)).collect::<Vec<_>>();
        let cases: Vec<f64> = (0..units).map(|u| if u % 5 == 0 { 0.0 } else { (value(u, salt) / 40.0).floor() }).collect();
        // One unit is empty, as parks and docks are.
        let people: Vec<f64> = (0..units).map(|u| if u == 5 { 0.0 } else { 50.0 + value(u, salt + 1) }).collect();
        let similar = Objective::homogeneity(&[field(0)]).unwrap();
        let equal = Objective::equality_absolute(&field(2), zones).unwrap();
        // Flows between any units, most of them not neighbours.
        let flows: Vec<_> = (0..units as u32).flat_map(|a| (1..6).map(move |k| (a, (a + k * k) % units as u32, value(a as usize, salt + k as usize)))).collect();
        let kept = Objective::moves(units, &flows, true).unwrap();
        vec![
            similar.clone(),
            Objective::homogeneity(&[field(0), field(1)]).unwrap(),
            equal.clone(),
            Objective::equality_squared(&field(2), zones).unwrap(),
            Objective::deviance(&cases, &people).unwrap(),
            Objective::chi_square(&cases, &people).unwrap(),
            kept.clone(),
            Objective::moves(units, &flows, false).unwrap(),
            Objective::weighted(vec![(equal.clone(), 1.0), (kept, 2.0)]).unwrap(),
            Objective::weighted(vec![(similar, 2.0), (equal, 1.0), (Objective::deviance(&cases, &people).unwrap(), 1.0)]).unwrap(),
        ]
    }

    /// A grid with a unit that alone joins two others to it.
    fn map() -> Graph {
        let mut edges: Vec<(u32, u32, f64)> = Vec::new();
        for u in 0..9u32 {
            if u % 3 < 2 {
                edges.push((u, u + 1, 1.0 + f64::from(u % 4)));
            }
            if u < 6 {
                edges.push((u, u + 3, 2.0));
            }
        }
        edges.extend([(8, 9, 0.0), (9, 10, 3.0)]);
        Graph::from_edges(11, edges)
    }

    #[test]
    fn the_best_division_is_found_for_every_goal() {
        let graph = map();
        let units: Vec<u32> = (0..11).collect();
        let mut compared = 0;
        for salt in 0..6 {
            for zones in [2, 3, 4] {
                for (which, objective) in objectives(11, zones, salt).iter().enumerate() {
                    for border in [0.0, 0.05] {
                        for fewest in [1, 2, 3] {
                            let goals: Vec<f64> = objective.weights().iter().zip(objective.one_zone()).map(|(w, s)| w / s.max(1.0)).collect();
                            let ties = Typical::ties(objective, &goals);
                            let typical = Typical { scores: vec![], weights: vec![], alone: vec![], goals, border, ties };
                            let control = Control::default();
                            let mut group = Group::new(&graph, objective, &typical, fewest, &units, GROUP_STEPS, &control);
                            let least = least_cost(&group, zones);
                            let found = group.divide(zones, f64::INFINITY);
                            let name = format!("goal {which} salt {salt} zones {zones} border {border} fewest {fewest}");
                            let Some(parts) = found else {
                                assert!(least.is_infinite(), "{name}: missed {least}");
                                continue;
                            };
                            assert_eq!(parts.len(), zones);
                            assert_eq!(parts.iter().fold(0, |m, p| m ^ p), (1 << 11) - 1, "{name}");
                            assert!(parts.iter().all(|&p| p.count_ones() as usize >= fewest && group.has_room(p, 1)), "{name}");
                            let cost = group.cost_of(parts.into_iter());
                            assert!((cost - least).abs() < 1e-9, "{name}: {cost} against {least}");
                            // A limit just above the best must not hide it, and one below must.
                            let mut again = Group::new(&graph, objective, &typical, fewest, &units, GROUP_STEPS, &control);
                            assert!(again.divide(zones, least + 1e-9).is_some(), "{name}");
                            assert!(again.divide(zones, least - 1e-9).is_none(), "{name}");
                            compared += 1;
                        }
                    }
                }
            }
        }
        assert!(compared > 600, "{compared}");
    }

    #[test]
    fn whole_maps_get_better_and_stay_valid() {
        let side = 15u32;
        let edges = (0..side * side).flat_map(|u| {
            let right = (u % side + 1 < side).then_some((u, u + 1, 1.0));
            right.into_iter().chain((u + side < side * side).then_some((u, u + side, 1.0)))
        });
        let graph = Graph::from_edges(225, edges.collect::<Vec<_>>());
        for objective in objectives(225, 40, 3) {
            let settings = Settings {
                zones: 40, runs: 10, seed: 2, compactness: 0.1, max_sweeps: 1000, gpu: false, annealing: true, exact_groups: false, fewest: 3, balance: true,
            };
            let before = design(&graph, &objective, &settings).unwrap();
            let typical = Typical::find(&graph, &objective, &settings, &Control::default()).unwrap();
            let mut gains = 0;
            for o in &before {
                let mut partition = o.partition.clone();
                gains += improve_groups(&graph, &objective, &typical, 3, &mut partition, &Control::default());
                partition.check(&graph).unwrap();
                assert_eq!(partition.zones(), 40);
                assert!(partition.sizes().iter().all(|&s| s >= 3));
                assert!(partition.sizes().iter().sum::<u32>() == 225);
                let after = typical.outcome(&graph, &objective, partition, 0, 0, true);
                assert!(after.combined <= o.combined + 1e-9, "{} after {}", after.combined, o.combined);
            }
            assert!(gains > 0);
        }
    }
}
