//! Keeping every zone at or above a smallest number of units.
//!
//! The moves of a search never take a zone below it, but the zonings they start
//! from may have smaller zones. Those join the neighbour that costs least, and
//! other zones are split where that helps the goals most, until the number of
//! zones is right again.

use crate::{
    error::{Error, input},
    graph::Graph,
    objective::Objective,
    partition::Partition,
    search::{Typical, merge_down},
};
use rand::{Rng, RngExt, seq::SliceRandom};
use std::collections::{BTreeMap, BinaryHeap};

/// Refuses minimums that no zoning can meet.
pub(crate) fn check(graph: &Graph, zones: usize, fewest: usize) -> Result<(), Error> {
    if fewest <= 1 {
        return Ok(());
    }
    let pieces = graph.components();
    let small = pieces.iter().filter(|p| p.len() < fewest).count();
    if small > 0 {
        return input(format!(
            "{small} separate pieces of the map have fewer than {fewest} areas, the fewest allowed in a zone; link the islands or lower that number"
        ));
    }
    let most: usize = pieces.iter().map(|p| p.len() / fewest).sum();
    if zones > most {
        return input(format!("with at least {fewest} areas in each zone, this map has room for {most} zones, not {zones}"));
    }
    Ok(())
}

/// Returns a zoning like `partition` with the same number of zones, none of
/// them with fewer than `fewest` units.
pub(crate) fn repaired(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    fewest: usize,
    partition: Partition,
    rng: &mut impl Rng,
) -> Result<Partition, Error> {
    if partition.sizes().iter().all(|&s| s as usize >= fewest) {
        return Ok(partition);
    }
    let wanted = partition.zones();
    let mut members = absorb(graph, objective, typical, fewest, &partition);
    if split(graph, objective, typical, fewest, wanted, &mut members, rng) {
        return labelled(graph, &members);
    }
    // Rare: hardly any room to spare. Start again from zones as small as
    // allowed, which leaves the most freedom.
    for _ in 0..20 {
        let packed = pack(graph, fewest, rng);
        if packed.len() >= wanted {
            return merge_down(graph, objective, typical, wanted, labelled(graph, &packed)?);
        }
    }
    input(format!("{wanted} zones with at least {fewest} areas each could not be made on this map; ask for fewer zones or fewer areas"))
}

fn labelled(graph: &Graph, members: &[Vec<u32>]) -> Result<Partition, Error> {
    let mut zone_of = vec![0; graph.len()];
    for (z, units) in (0..).zip(members) {
        units.iter().for_each(|&u| zone_of[u as usize] = z);
    }
    Partition::new(graph, zone_of, members.len())
}

/// Joins every zone that is too small to its cheapest neighbour. Returns the
/// units of the zones left.
fn absorb(graph: &Graph, objective: &Objective, typical: &Typical, fewest: usize, partition: &Partition) -> Vec<Vec<u32>> {
    let width = objective.width();
    let nothing = vec![0.0; width];
    let mut zone_of = partition.zone_of().to_vec();
    let mut sums = partition.sums(objective);
    let mut members = vec![Vec::new(); partition.zones()];
    (0..).zip(&zone_of).for_each(|(u, &z)| members[z as usize].push(u));
    let mut small: Vec<usize> = (0..members.len()).filter(|&z| members[z].len() < fewest).rev().collect();
    while let Some(zone) = small.pop() {
        // It may have grown, or joined another, since it was listed.
        if members[zone].is_empty() || members[zone].len() >= fewest {
            continue;
        }
        let mut around: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
        for (n, border) in members[zone].iter().flat_map(|&u| graph.borders(u)) {
            if zone_of[n as usize] as usize != zone {
                around.entry(zone_of[n as usize]).or_default().0 += border;
            }
        }
        for (n, tie) in typical.ties.iter().flat_map(|ties| members[zone].iter().flat_map(|&u| ties.borders(u))) {
            if let Some(entry) = around.get_mut(&zone_of[n as usize]) {
                entry.1 += tie;
            }
        }
        let own = &sums[zone * width..][..width];
        let cost = |(&z, &(border, tie)): (&u32, &(f64, f64))| {
            let other = &sums[z as usize * width..][..width];
            objective.zone(other, own, 1.0, &typical.goals) - objective.zone(other, &nothing, 1.0, &typical.goals)
                - border * typical.border
                - tie
        };
        let best = around.iter().map(|o| (cost(o), *o.0)).min_by(|a, b| a.0.total_cmp(&b.0));
        // Pieces of the map with too few units were refused by `check`.
        let to = best.expect("a neighbour of a zone that is too small").1;
        for u in std::mem::take(&mut members[zone]) {
            zone_of[u as usize] = to;
            members[to as usize].push(u);
        }
        for i in 0..width {
            sums[to as usize * width + i] += sums[zone * width + i];
        }
        small.push(to as usize);
    }
    members.retain(|m| !m.is_empty());
    members
}

struct Cut {
    gain: f64,
    zone: usize,
    side: Vec<u32>,
}

impl Ord for Cut {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.gain.total_cmp(&other.gain).then(other.zone.cmp(&self.zone))
    }
}
impl PartialOrd for Cut {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Cut {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Cut {}

/// Splits zones, the most useful split first, until there are `wanted`. False
/// if that cannot be done.
fn split(
    graph: &Graph,
    objective: &Objective,
    typical: &Typical,
    fewest: usize,
    wanted: usize,
    members: &mut Vec<Vec<u32>>,
    rng: &mut impl Rng,
) -> bool {
    if members.len() >= wanted {
        return members.len() == wanted;
    }
    let mut tree = Tree::new(graph.len());
    let mut zone_of = vec![0; graph.len()];
    for (zone, units) in members.iter().enumerate() {
        units.iter().for_each(|&u| zone_of[u as usize] = zone);
    }
    let mut sizes: Vec<usize> = members.iter().map(Vec::len).collect();
    let mut cuts: BinaryHeap<Cut> = BinaryHeap::new();
    // Cuts still to come for each zone. When they run out, it is searched again.
    let mut waiting = vec![0; members.len()];
    for (zone, units) in members.iter().enumerate() {
        let found = tree.cuts(graph, objective, typical, fewest, &zone_of, units, rng);
        waiting[zone] = found.len();
        cuts.extend(found);
    }
    while members.len() < wanted {
        let Some(Cut { zone, side, .. }) = cuts.pop() else { return false };
        waiting[zone] -= 1;
        let mut changed = vec![];
        if sizes[zone] >= side.len() + fewest {
            let new = members.len();
            side.iter().for_each(|&u| zone_of[u as usize] = new);
            sizes[zone] -= side.len();
            sizes.push(side.len());
            waiting.push(0);
            members.push(side);
            changed.push(new);
        }
        if waiting[zone] == 0 {
            changed.push(zone);
        }
        for z in changed {
            members[z].retain(|&u| zone_of[u as usize] == z);
            let found = tree.cuts(graph, objective, typical, fewest, &zone_of, &members[z], rng);
            waiting[z] = found.len();
            cuts.extend(found);
        }
    }
    for (z, units) in members.iter_mut().enumerate() {
        units.retain(|&u| zone_of[u as usize] == z);
    }
    true
}

const NONE: u32 = u32::MAX;

/// A random tree through the neighbours in one zone. Cutting any of its
/// branches leaves two whole parts.
struct Tree {
    /// Position of each unit in `order`; `NONE` outside the zone.
    place: Vec<u32>,
    /// Units and the position of the one each hangs from, which comes earlier.
    order: Vec<(u32, u32)>,
}

impl Tree {
    fn new(units: usize) -> Self {
        Self { place: vec![NONE; units], order: Vec::new() }
    }

    /// Long and thin when `deep`, which gives cuts of all sizes.
    fn grow(&mut self, graph: &Graph, start: u32, inside: impl Fn(u32) -> bool, deep: bool, rng: &mut impl Rng) {
        self.order.clear();
        let mut open = vec![(start, 0)];
        let mut around: Vec<u32> = Vec::new();
        while !open.is_empty() {
            let next = if deep { open.len() - 1 } else { rng.random_range(0..open.len()) };
            let (u, from) = open.swap_remove(next);
            if self.place[u as usize] != NONE {
                continue;
            }
            let at = self.order.len() as u32;
            self.place[u as usize] = at;
            self.order.push((u, from));
            around.clear();
            around.extend(graph.neighbours(u).iter().filter(|&&n| inside(n) && self.place[n as usize] == NONE));
            around.shuffle(rng);
            open.extend(around.iter().map(|&n| (n, at)));
        }
    }

    fn clear(&mut self) {
        self.order.iter().for_each(|&(u, _)| self.place[u as usize] = NONE);
    }

    /// The most useful cuts through one tree. They do not overlap, so each can
    /// still be made after the others, as long as enough units stay behind.
    #[allow(clippy::too_many_arguments)]
    fn cuts(
        &mut self,
        graph: &Graph,
        objective: &Objective,
        typical: &Typical,
        fewest: usize,
        zone_of: &[usize],
        units: &[u32],
        rng: &mut impl Rng,
    ) -> Vec<Cut> {
        const MOST: usize = 64;
        if units.len() < 2 * fewest {
            return vec![];
        }
        let width = objective.width();
        let nothing = vec![0.0; width];
        let zone = zone_of[units[0] as usize];
        for attempt in 0..4 {
            self.grow(graph, units[rng.random_range(0..units.len())], |n| zone_of[n as usize] == zone, attempt > 0, rng);
            let count = self.order.len();
            let mut sizes = vec![1usize; count];
            let mut sums = vec![0.0; count * width];
            for (i, &(u, _)) in self.order.iter().enumerate() {
                sums[i * width..][..width].copy_from_slice(objective.unit(u));
            }
            for i in (1..count).rev() {
                let from = self.order[i].1 as usize;
                sizes[from] += sizes[i];
                for k in 0..width {
                    sums[from * width + k] += sums[i * width + k];
                }
            }
            self.clear();
            let whole = &sums[..width];
            let before = objective.zone(whole, &nothing, 1.0, &typical.goals);
            let gain = |i: usize| {
                let part = &sums[i * width..][..width];
                before - objective.zone(part, &nothing, 1.0, &typical.goals) - objective.zone(whole, part, -1.0, &typical.goals)
            };
            let allowed = (1..count).filter(|&i| sizes[i] >= fewest && count - sizes[i] >= fewest);
            let mut options: Vec<(f64, usize)> = allowed.map(|i| (gain(i), i)).collect();
            if options.is_empty() {
                continue;
            }
            let better = |a: &(f64, usize), b: &(f64, usize)| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1));
            // Many of the best overlap, so more are looked at than are used.
            if options.len() > 8 * MOST {
                options.select_nth_unstable_by(8 * MOST, better);
                options.truncate(8 * MOST);
            }
            options.sort_unstable_by(better);
            // The cut each unit falls under, and whether one lies further out.
            const NO: usize = usize::MAX;
            let (mut under, mut beyond) = (vec![NO; count], vec![false; count]);
            let mut chosen: Vec<Cut> = Vec::new();
            for (gain, at) in options {
                let from = |i: usize| self.order[i].1 as usize;
                let inside_another = || std::iter::successors(Some(at), |&i| (i > 0).then(|| from(i))).any(|i| under[i] != NO);
                if chosen.len() == MOST || beyond[at] || inside_another() {
                    continue;
                }
                under[at] = chosen.len();
                chosen.push(Cut { gain, zone, side: vec![] });
                let mut i = at;
                while i > 0 && !beyond[from(i)] {
                    i = from(i);
                    beyond[i] = true;
                }
            }
            for i in 1..count {
                if under[i] == NO {
                    under[i] = under[self.order[i].1 as usize];
                }
                if under[i] != NO {
                    chosen[under[i]].side.push(self.order[i].0);
                }
            }
            return chosen;
        }
        vec![]
    }
}

/// Covers the map with zones of just enough units, or a few more.
fn pack(graph: &Graph, fewest: usize, rng: &mut impl Rng) -> Vec<Vec<u32>> {
    let mut tree = Tree::new(graph.len());
    let mut zones: Vec<Vec<u32>> = Vec::new();
    for piece in graph.components() {
        tree.grow(graph, piece[rng.random_range(0..piece.len())], |_| true, true, rng);
        // From the tips inwards, branches are cut off once they are big enough.
        let mut held: Vec<Vec<u32>> = tree.order.iter().map(|&(u, _)| vec![u]).collect();
        let mut zone_at = vec![usize::MAX; held.len()];
        for i in (1..held.len()).rev() {
            let units = std::mem::take(&mut held[i]);
            if units.len() >= fewest {
                zone_at[i] = zones.len();
                zones.push(units);
            } else {
                held[tree.order[i].1 as usize].extend(units);
            }
        }
        let rest = std::mem::take(&mut held[0]);
        if rest.len() >= fewest {
            zones.push(rest);
        } else {
            // What is left at the root hangs together with a branch cut off it.
            let mut left = vec![false; tree.order.len()];
            rest.iter().for_each(|&u| left[tree.place[u as usize] as usize] = true);
            let next = (1..left.len()).find(|&i| zone_at[i] != usize::MAX && left[tree.order[i].1 as usize]);
            zones[zone_at[next.expect("a branch, as the piece has enough units")]].extend(rest);
        }
        tree.clear();
    }
    zones
}
