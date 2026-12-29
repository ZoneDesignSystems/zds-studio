//! Every possible zoning of a small map: how many there are, each of them in
//! turn, or any one of them by its number.
//!
//! This is a frontier method. Units are taken in a fixed order, and only what
//! happens along the edge between the units taken and those still to come
//! matters for the rest. Zones that look the same along that edge share one
//! state, so billions of zonings fit in a graph of some thousands of states,
//! where each path from start to end is one zoning. Counting the paths onward
//! from each state gives the number of zonings, lets a walk pass by dead ends,
//! and leads straight to zoning number *n*, which makes random draws fair.
//!
//! A state holds the pieces of zones that reach the edge, which of them were
//! found to be in different zones, their sizes up to the fewest units allowed,
//! and the number of zones already finished.

use crate::{error::Error, graph::Graph, search::Control};
use std::collections::HashMap;

/// A set of units, one bit for each.
pub(crate) type Units = u64;

/// Most units that a map can have here.
pub const MOST_UNITS: usize = Units::BITS as usize;
/// States after which the map is given up as too wide. They need about 300 MB.
const MOST_STATES: usize = 4_000_000;
/// Pieces of zones that can reach the edge together.
const PIECES: usize = 15;
/// In place of a piece's new number: its zone is finished.
const FINISHED: u64 = 15;

/// One step onward from a state.
#[derive(Clone, Copy)]
struct Step {
    next: u32,
    /// Pieces that the new unit joins together.
    joined: u16,
    /// New number of each piece, four bits each, and last that of the new unit.
    numbers: u64,
}

/// The states before one unit is taken.
struct Layer {
    /// Where each state's steps begin, and the end of the last.
    starts: Vec<u32>,
    steps: Vec<Step>,
    /// Ways to finish from each state.
    ways: Vec<u128>,
}

pub struct Zonings {
    order: Vec<u32>,
    layers: Vec<Layer>,
}

/// A walk that has come as far as some state.
#[derive(Clone)]
struct Walk {
    depth: usize,
    state: u32,
    /// Units of each piece that reaches the edge.
    pieces: [Units; PIECES],
    finished: Vec<Units>,
}

/// Part of all zonings, to share the work between threads.
pub(crate) struct Share {
    /// Number of its first zoning.
    pub first: u128,
    walk: Walk,
}

/// What a state is known by.
#[derive(Clone, Default)]
struct State {
    finished: u8,
    /// Piece of each unit along the edge.
    piece: Vec<u8>,
    size: Vec<u8>,
    /// Pieces known to be in other zones, one bit for each.
    apart: Vec<u16>,
}

impl State {
    fn key(&self) -> Vec<u8> {
        let apart = self.apart.iter().flat_map(|a| a.to_le_bytes());
        [self.finished].into_iter().chain(self.piece.iter().copied()).chain(self.size.iter().copied()).chain(apart).collect()
    }
}

impl Zonings {
    /// Prepares all zonings with this many zones and at least `fewest` units in
    /// each. `None` means that the map is too large or too wide for it.
    pub fn new(graph: &Graph, zones: usize, fewest: usize, control: &Control) -> Result<Option<Self>, Error> {
        let units = graph.len();
        if units == 0 || units > MOST_UNITS || zones == 0 || zones > units {
            return Ok(None);
        }
        let fewest = fewest.clamp(1, MOST_UNITS + 1);
        let order = order(graph);
        let mut place = vec![0; units];
        order.iter().enumerate().for_each(|(i, &u)| place[u as usize] = i);
        let mut layers: Vec<Layer> = Vec::with_capacity(units);
        let mut edge: Vec<u32> = Vec::new();
        let mut states = vec![State::default()];
        let mut total = 1;
        for (depth, &unit) in order.iter().enumerate() {
            let near: Vec<bool> = edge.iter().map(|u| graph.neighbours(unit).contains(u)).collect();
            let stays = |u: u32| graph.neighbours(u).iter().any(|&n| place[n as usize] > depth);
            let kept: Vec<bool> = edge.iter().map(|&u| stays(u)).collect();
            let unit_stays = stays(unit);
            let left = units - depth - 1;
            let mut known: HashMap<Vec<u8>, u32> = HashMap::new();
            let mut next_states = Vec::new();
            let mut layer = Layer { starts: vec![0], steps: Vec::new(), ways: Vec::new() };
            for state in &states {
                if control.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                let around = state.piece.iter().zip(&near).filter(|(_, near)| **near).fold(0u16, |m, (&p, _)| m | 1 << p);
                // Every set of the pieces around that may be one zone.
                let mut joined = around;
                loop {
                    let clash = bits(joined).any(|p| state.apart[p] & joined != 0);
                    if !clash {
                        let Some((next, numbers)) = state.join(joined, around, &kept, unit_stays, fewest) else { return Ok(None) };
                        if next.can_give(zones, fewest, left) {
                            let new = next_states.len() as u32;
                            let next_id = *known.entry(next.key()).or_insert(new);
                            if next_id == new {
                                next_states.push(next);
                            }
                            layer.steps.push(Step { next: next_id, joined, numbers });
                        }
                    }
                    if joined == 0 {
                        break;
                    }
                    joined = (joined - 1) & around;
                }
                layer.starts.push(layer.steps.len() as u32);
                if total + next_states.len() > MOST_STATES {
                    return Ok(None);
                }
            }
            total += next_states.len();
            layers.push(layer);
            edge = edge.iter().zip(&kept).filter(|(_, kept)| **kept).map(|(&u, _)| u).chain(unit_stays.then_some(unit)).collect();
            states = next_states;
        }
        // Only finished zonings with the right number of zones are left now, in
        // one state at most. Work back from there, dropping all dead ends.
        let mut ways = vec![1; states.len()];
        for layer in layers.iter_mut().rev() {
            let (mut starts, mut steps) = (vec![0], Vec::new());
            for range in layer.starts.windows(2) {
                let own = layer.steps[range[0] as usize..range[1] as usize].iter().filter(|s| ways[s.next as usize] > 0);
                steps.extend(own.clone());
                starts.push(steps.len() as u32);
                layer.ways.push(own.map(|s| ways[s.next as usize]).sum());
            }
            (layer.starts, layer.steps) = (starts, steps);
            ways = layer.ways.clone();
        }
        Ok(Some(Self { order, layers }))
    }

    /// How many zonings there are.
    pub fn count(&self) -> u128 {
        self.layers[0].ways[0]
    }

    fn start(&self) -> Walk {
        Walk { depth: 0, state: 0, pieces: [0; PIECES], finished: Vec::new() }
    }

    fn steps(&self, walk: &Walk) -> &[Step] {
        let layer = &self.layers[walk.depth];
        &layer.steps[layer.starts[walk.state as usize] as usize..layer.starts[walk.state as usize + 1] as usize]
    }

    /// Ways to finish after a step from this depth.
    fn ways(&self, depth: usize, step: &Step) -> u128 {
        self.layers.get(depth + 1).map_or(1, |l| l.ways[step.next as usize])
    }

    fn take(&self, walk: &mut Walk, step: &Step) {
        let mut own: Units = 1 << self.order[walk.depth];
        let mut pieces = [0; PIECES];
        for (p, &units) in walk.pieces.iter().enumerate().take_while(|(_, units)| **units != 0) {
            if step.joined >> p & 1 == 1 {
                own |= units;
                continue;
            }
            match step.numbers >> (4 * p) & 15 {
                FINISHED => walk.finished.push(units),
                number => pieces[number as usize] = units,
            }
        }
        match step.numbers >> 60 {
            FINISHED => walk.finished.push(own),
            number => pieces[number as usize] = own,
        }
        walk.pieces = pieces;
        walk.depth += 1;
        walk.state = step.next;
    }

    /// The zones of one zoning, by its number from 0.
    pub(crate) fn zoning(&self, mut number: u128) -> Vec<Units> {
        assert!(number < self.count(), "there is no such zoning");
        let mut walk = self.start();
        while walk.depth < self.layers.len() {
            let step = self.steps(&walk).iter().find(|step| {
                let ways = self.ways(walk.depth, step);
                let here = number < ways;
                if !here {
                    number -= ways;
                }
                here
            });
            let step = *step.expect("the numbers of ways add up");
            self.take(&mut walk, &step);
        }
        walk.finished
    }

    /// Splits all zonings into shares of at most `most`, in order.
    pub(crate) fn shares(&self, most: u128) -> Vec<Share> {
        let mut shares = Vec::new();
        if self.count() > 0 {
            self.split(self.start(), 0, self.count(), most.max(1), &mut shares);
        }
        shares
    }

    fn split(&self, walk: Walk, mut first: u128, count: u128, most: u128, shares: &mut Vec<Share>) {
        if count <= most || walk.depth == self.layers.len() {
            shares.push(Share { first, walk });
            return;
        }
        for step in self.steps(&walk) {
            let count = self.ways(walk.depth, step);
            let mut walk = walk.clone();
            self.take(&mut walk, step);
            self.split(walk, first, count, most, shares);
            first += count;
        }
    }

    /// Shows every zoning of a share to `visit`, in the order of their numbers.
    pub(crate) fn visit(&self, share: &Share, visit: &mut impl FnMut(&[Units])) {
        let mut walk = share.walk.clone();
        self.go(&mut walk, visit);
    }

    fn go(&self, walk: &mut Walk, visit: &mut impl FnMut(&[Units])) {
        if walk.depth == self.layers.len() {
            visit(&walk.finished);
            return;
        }
        let (depth, state, pieces, finished) = (walk.depth, walk.state, walk.pieces, walk.finished.len());
        for step in self.steps(walk) {
            self.take(walk, step);
            self.go(walk, visit);
            (walk.depth, walk.state, walk.pieces) = (depth, state, pieces);
            walk.finished.truncate(finished);
        }
    }
}

impl State {
    /// The state after a unit joins some of the pieces around it, and the new
    /// numbers of the pieces. `finished` is above any number of zones when a
    /// zone was finished with too few units. `None` means too many pieces.
    fn join(&self, joined: u16, around: u16, kept: &[bool], unit_stays: bool, fewest: usize) -> Option<(State, u64)> {
        let pieces = self.size.len();
        // The new unit's piece comes after the old ones for now.
        let own = pieces;
        let now = |p: usize| if joined >> p & 1 == 1 { own } else { p };
        let mut numbers = [FINISHED as u8; PIECES + 1];
        let mut next = State { finished: self.finished, ..State::default() };
        let mut used = Vec::with_capacity(pieces + 1);
        let along = self.piece.iter().zip(kept).filter(|(_, kept)| **kept).map(|(&p, _)| now(p as usize));
        for p in along.chain(unit_stays.then_some(own)) {
            if numbers[p] == FINISHED as u8 {
                if used.len() == PIECES {
                    return None;
                }
                numbers[p] = used.len() as u8;
                used.push(p);
            }
            next.piece.push(numbers[p]);
        }
        let size = |p: usize| match p == own {
            true => bits(joined).fold(1, |s, q| s + self.size[q] as usize).min(fewest),
            false => self.size[p] as usize,
        };
        let apart = |p: usize| match p == own {
            true => bits(joined).fold(around & !joined, |m, q| m | self.apart[q]),
            false => self.apart[p],
        };
        for &p in &used {
            next.size.push(size(p) as u8);
            let mut others = 0;
            for q in bits(apart(p)).map(now).chain((p != own && around >> p & 1 == 1).then_some(own)) {
                if numbers[q] != FINISHED as u8 {
                    others |= 1 << numbers[q];
                }
            }
            next.apart.push(others);
        }
        for p in (0..pieces).filter(|&p| now(p) == p).chain([own]) {
            if numbers[p] == FINISHED as u8 {
                next.finished = if size(p) < fewest { u8::MAX } else { next.finished.saturating_add(1) };
            }
            if next.finished == u8::MAX {
                break;
            }
        }
        let packed = (0..pieces).fold(0, |m, p| m | u64::from(numbers[p]) << (4 * p)) | u64::from(numbers[own]) << 60;
        Some((next, packed))
    }

    /// Whether this could still end with the right number of zones.
    fn can_give(&self, zones: usize, fewest: usize, left: usize) -> bool {
        let done = self.finished as usize;
        if left == 0 {
            return done == zones;
        }
        let large = self.size.iter().filter(|&&s| s as usize >= fewest).count();
        let small: usize = self.size.iter().map(|&s| s as usize).filter(|&s| s < fewest).sum();
        let least = done + usize::from(!self.size.is_empty());
        least <= zones && zones <= done + large + (small + left) / fewest
    }
}

fn bits(mut set: u16) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let next = (set != 0).then(|| set.trailing_zeros() as usize);
        set &= set.wrapping_sub(1);
        next
    })
}

/// An order of the units that keeps the edge short. Tries each unit as the
/// first, and goes on with the one that lengthens the edge least.
fn order(graph: &Graph) -> Vec<u32> {
    let units = graph.len();
    let from = |first: u32| {
        let mut taken = vec![false; units];
        let mut order = Vec::with_capacity(units);
        let mut next = Some(first);
        let mut cost = 0.0;
        while let Some(unit) = next {
            taken[unit as usize] = true;
            order.push(unit);
            let open = |u: u32, with: Option<u32>| graph.neighbours(u).iter().any(|&n| !taken[n as usize] && Some(n) != with);
            let edge: Vec<u32> = order.iter().copied().filter(|&u| open(u, None)).collect();
            cost += 3f64.powi(edge.len() as i32);
            // The longest on the edge breaks ties, so that none is left behind.
            next = (0..units as u32).filter(|&u| !taken[u as usize]).min_by_key(|&u| {
                let length = edge.iter().filter(|&&e| open(e, Some(u))).count() + usize::from(open(u, Some(u)));
                let oldest = edge.iter().position(|e| graph.neighbours(u).contains(e)).unwrap_or(units);
                (length, oldest, u)
            });
        }
        (cost, order)
    };
    (0..units as u32).map(from).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a unit").1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn grid(side: u32) -> Graph {
        let edges = (0..side * side).flat_map(|u| {
            let right = (u % side + 1 < side).then_some((u, u + 1, 1.0));
            right.into_iter().chain((u + side < side * side).then_some((u, u + side, 1.0)))
        });
        Graph::from_edges((side * side) as usize, edges.collect::<Vec<_>>())
    }

    fn all(graph: &Graph, zones: usize, fewest: usize) -> Zonings {
        Zonings::new(graph, zones, fewest, &Control::default()).unwrap().unwrap()
    }

    /// Every division into whole zones, by trying all labels.
    fn brute(graph: &Graph, zones: usize, fewest: usize) -> HashSet<Vec<Units>> {
        fn go(graph: &Graph, unit: usize, parts: &mut Vec<Units>, zones: usize, fewest: usize, out: &mut HashSet<Vec<Units>>) {
            if unit == graph.len() {
                if parts.len() == zones && parts.iter().all(|&p| p.count_ones() as usize >= fewest && whole(graph, p)) {
                    out.insert(sorted(parts));
                }
                return;
            }
            for i in 0..parts.len() {
                parts[i] |= 1 << unit;
                go(graph, unit + 1, parts, zones, fewest, out);
                parts[i] &= !(1 << unit);
            }
            if parts.len() < zones {
                parts.push(1 << unit);
                go(graph, unit + 1, parts, zones, fewest, out);
                parts.pop();
            }
        }
        let mut out = HashSet::new();
        go(graph, 0, &mut Vec::new(), zones, fewest, &mut out);
        out
    }

    fn whole(graph: &Graph, part: Units) -> bool {
        let mut seen = part & part.wrapping_neg();
        loop {
            let wider = (0..graph.len() as u32).filter(|&u| seen >> u & 1 == 1).fold(seen, |m, u| {
                graph.neighbours(u).iter().fold(m, |m, &n| m | 1 << n)
            }) & part;
            if wider == seen {
                return seen == part;
            }
            seen = wider;
        }
    }

    fn sorted(parts: &[Units]) -> Vec<Units> {
        let mut parts = parts.to_vec();
        parts.sort_unstable();
        parts
    }

    #[test]
    fn counts_agree_with_published_ones() {
        // OEIS A145835: divisions of an n by n grid into any number of parts.
        for (side, expected) in [(1, 1), (2, 12), (3, 1434), (4, 1_691_690), (5, 19_719_299_768)] {
            let graph = grid(side);
            let total: u128 = (1..=graph.len()).map(|zones| all(&graph, zones, 1).count()).sum();
            assert_eq!(total, expected, "side {side}");
        }
    }

    #[test]
    fn every_zoning_is_met_once_and_has_its_number() {
        let (mut maps, mut met) = (0, 0);
        for salt in 0..40u32 {
            // Random maps, some in pieces, some cut in two by one unit.
            let units = 7 + salt % 4;
            let mix = |a: u32, b: u32| (a * 7919 + b * 104_729 + salt * 1_299_709).wrapping_mul(2_654_435_761) >> 16;
            let edges = (0..units).flat_map(|a| (a + 1..units).map(move |b| (a, b, 1.0)));
            let graph = Graph::from_edges(units as usize, edges.filter(|e| mix(e.0, e.1) % 100 < 18 + salt).collect::<Vec<_>>());
            for zones in 1..=5 {
                for fewest in 1..=3 {
                    let expected = brute(&graph, zones, fewest);
                    let zonings = all(&graph, zones, fewest);
                    assert_eq!(zonings.count(), expected.len() as u128, "salt {salt} zones {zones} fewest {fewest}");
                    let (mut found, mut number) = (HashSet::new(), 0);
                    for share in zonings.shares(7) {
                        assert_eq!(number, share.first);
                        zonings.visit(&share, &mut |parts| {
                            assert_eq!(parts, zonings.zoning(number));
                            assert!(found.insert(sorted(parts)));
                            number += 1;
                        });
                    }
                    assert_eq!(found, expected);
                    maps += usize::from(!expected.is_empty());
                    met += expected.len();
                }
            }
        }
        assert!(maps > 200 && met > 20_000, "{maps} {met}");
    }

    #[test]
    fn maps_too_large_are_refused() {
        assert!(Zonings::new(&grid(9), 5, 1, &Control::default()).unwrap().is_none());
    }
}
