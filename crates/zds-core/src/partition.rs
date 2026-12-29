//! An assignment of units to zones, and the checks that keep zones whole.

use crate::{error::{Error, input}, graph::Graph, objective::Objective};
use rand::{Rng, RngExt, seq::SliceRandom};

const NONE: u32 = u32::MAX;

#[derive(Debug, Clone)]
pub struct Partition {
    zone_of: Vec<u32>,
    sizes: Vec<u32>,
}

impl Partition {
    /// Takes zone labels `0..zones`; every zone must be used and contiguous.
    pub fn new(graph: &Graph, zone_of: Vec<u32>, zones: usize) -> Result<Self, Error> {
        if zone_of.len() != graph.len() {
            return input("the zoning and the map have different numbers of units");
        }
        let mut sizes = vec![0; zones];
        for &z in &zone_of {
            match sizes.get_mut(z as usize) {
                Some(size) => *size += 1,
                None => return input(format!("zone label {z} is out of range")),
            }
        }
        let partition = Self { zone_of, sizes };
        partition.check(graph)?;
        Ok(partition)
    }

    /// Grows `zones` contiguous zones from random seeds until every unit has
    /// one. Each separate piece of the map is guaranteed a seed.
    pub fn random(graph: &Graph, zones: usize, rng: &mut impl Rng) -> Result<Self, Error> {
        let pieces = graph.components();
        if zones == 0 || zones > graph.len() {
            return input(format!("the number of zones must be between 1 and {}", graph.len()));
        }
        if zones < pieces.len() {
            return input(format!(
                "the map has {} separate pieces, so it cannot form {zones} contiguous zones; link the islands or ask for more zones",
                pieces.len()
            ));
        }
        let mut seeds: Vec<u32> = pieces.iter().map(|p| p[rng.random_range(0..p.len())]).collect();
        let mut rest: Vec<u32> = (0..graph.len() as u32).filter(|u| !seeds.contains(u)).collect();
        rest.shuffle(rng);
        seeds.extend(rest.into_iter().take(zones - pieces.len()));

        let mut zone_of = vec![NONE; graph.len()];
        let mut sizes = vec![0; zones];
        let mut frontier: Vec<(u32, u32)> = seeds.iter().enumerate().map(|(z, &u)| (u, z as u32)).collect();
        // Place all seeds before growing, so no zone is swallowed.
        for &(u, z) in &frontier {
            zone_of[u as usize] = z;
            sizes[z as usize] = 1;
        }
        frontier = frontier
            .into_iter()
            .flat_map(|(u, z)| graph.neighbours(u).iter().map(move |&n| (n, z)))
            .collect();
        while !frontier.is_empty() {
            let (u, z) = frontier.swap_remove(rng.random_range(0..frontier.len()));
            if zone_of[u as usize] == NONE {
                zone_of[u as usize] = z;
                sizes[z as usize] += 1;
                let open = graph.neighbours(u).iter().filter(|&&n| zone_of[n as usize] == NONE);
                frontier.extend(open.map(|&n| (n, z)));
            }
        }
        Ok(Self { zone_of, sizes })
    }

    pub fn zone_of(&self) -> &[u32] {
        &self.zone_of
    }

    pub fn zones(&self) -> usize {
        self.sizes.len()
    }

    /// Units in each zone.
    pub fn sizes(&self) -> &[u32] {
        &self.sizes
    }

    /// Confirms from scratch that every zone is non-empty and contiguous.
    pub fn check(&self, graph: &Graph) -> Result<(), Error> {
        if let Some(z) = self.sizes.iter().position(|&s| s == 0) {
            return input(format!("zone {z} is empty"));
        }
        let mut seen = vec![false; graph.len()];
        let (mut pieces, mut queue) = (0, Vec::new());
        for start in 0..graph.len() as u32 {
            if std::mem::replace(&mut seen[start as usize], true) {
                continue;
            }
            pieces += 1;
            queue.push(start);
            while let Some(u) = queue.pop() {
                for &n in graph.neighbours(u) {
                    if self.zone_of[n as usize] == self.zone_of[u as usize] && !std::mem::replace(&mut seen[n as usize], true) {
                        queue.push(n);
                    }
                }
            }
        }
        if pieces != self.zones() {
            return input(format!("{} zones form {pieces} separate pieces", self.zones()));
        }
        Ok(())
    }

    /// Total length of border between different zones.
    pub fn cut(&self, graph: &Graph) -> f64 {
        graph
            .edges()
            .filter(|&(a, b, _)| self.zone_of[a as usize] != self.zone_of[b as usize])
            .map(|(_, _, w)| w)
            .sum()
    }

    /// Score of each part of the objective, computed from scratch.
    pub fn scores(&self, objective: &Objective) -> Vec<f64> {
        let mut scores = objective.scores(&self.sums(objective));
        objective.ties().iter().for_each(|(part, ties)| scores[*part] += self.cut(ties));
        scores
    }

    /// The scores added up by weight. Parts measured in different units are not
    /// comparable here; the search rescales them first.
    pub fn score(&self, objective: &Objective) -> f64 {
        self.scores(objective).iter().zip(objective.weights()).map(|(s, w)| s * w).sum()
    }

    pub(crate) fn sums(&self, objective: &Objective) -> Vec<f64> {
        let width = objective.width();
        let mut sums = vec![0.0; self.zones() * width];
        for (unit, &z) in self.zone_of.iter().enumerate() {
            let row = &mut sums[z as usize * width..][..width];
            row.iter_mut().zip(objective.unit(unit as u32)).for_each(|(s, v)| *s += v);
        }
        sums
    }

    pub(crate) fn move_unit(&mut self, unit: u32, to: u32) {
        let from = std::mem::replace(&mut self.zone_of[unit as usize], to);
        self.sizes[from as usize] -= 1;
        self.sizes[to as usize] += 1;
    }
}

/// Reusable workspace for testing whether a unit can leave its zone.
///
/// The zone stays whole exactly when the unit's neighbours in the zone can
/// still reach one another. A search spreads from each of them in turn, one
/// step at a time. It ends when all have met, or when one group has nowhere
/// left to go, so cutting off a small part of a huge zone is found out without
/// walking through the rest. That is exact for any shape, including zones with
/// holes.
pub(crate) struct LeaveTest {
    /// Round in which each unit was last reached, and by which search.
    stamp: Vec<u32>,
    owner: Vec<u32>,
    round: u32,
    /// Units reached by each search, and how many of them have been expanded.
    queues: Vec<(Vec<u32>, usize)>,
    /// Group each search belongs to, named after one of its searches.
    group: Vec<usize>,
}

impl LeaveTest {
    pub fn new(units: usize) -> Self {
        Self { stamp: vec![0; units], owner: vec![0; units], round: 0, queues: Vec::new(), group: Vec::new() }
    }

    pub fn can_leave(&mut self, graph: &Graph, partition: &Partition, unit: u32) -> bool {
        let zone = partition.zone_of[unit as usize];
        if partition.sizes[zone as usize] == 1 {
            return false;
        }
        let inside = |u: u32| u != unit && partition.zone_of[u as usize] == zone;
        if self.round == u32::MAX {
            self.stamp.fill(0);
            self.round = 0;
        }
        self.round += 1;
        let mut searches = 0;
        for &n in graph.neighbours(unit).iter().filter(|&&n| inside(n)) {
            if searches == self.queues.len() {
                self.queues.push((Vec::new(), 0));
            }
            let (queue, next) = &mut self.queues[searches];
            queue.clear();
            queue.push(n);
            *next = 0;
            self.stamp[n as usize] = self.round;
            self.owner[n as usize] = searches as u32;
            searches += 1;
        }
        self.group.clear();
        self.group.extend(0..searches);
        let mut groups = searches;
        while groups > 1 {
            for search in 0..searches {
                let (queue, next) = &mut self.queues[search];
                let Some(&u) = queue.get(*next) else { continue };
                *next += 1;
                for &n in graph.neighbours(u) {
                    if !inside(n) {
                        continue;
                    }
                    if self.stamp[n as usize] != self.round {
                        self.stamp[n as usize] = self.round;
                        self.owner[n as usize] = search as u32;
                        queue.push(n);
                        continue;
                    }
                    let (mine, met) = (self.group[search], self.group[self.owner[n as usize] as usize]);
                    if mine != met {
                        self.group.iter_mut().filter(|g| **g == met).for_each(|g| *g = mine);
                        groups -= 1;
                        if groups == 1 {
                            return true;
                        }
                    }
                }
            }
            let stuck = |g: usize| (0..searches).all(|i| self.group[i] != g || self.queues[i].1 == self.queues[i].0.len());
            if (0..searches).any(|i| self.group[i] == i && stuck(i)) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn leaving_is_allowed_exactly_when_the_zone_stays_whole() {
        // A grid with some cells and links left out, so that zones have holes,
        // tendrils and bridges.
        const SIDE: u32 = 14;
        let mut rng = ChaCha8Rng::seed_from_u64(7);
        let (mut yes, mut no) = (0, 0);
        for _ in 0..30 {
            let mut edges = Vec::new();
            for u in 0..SIDE * SIDE {
                for (ok, n) in [(u % SIDE + 1 < SIDE, u + 1), (u + SIDE < SIDE * SIDE, u + SIDE)] {
                    if ok && rng.random::<f64>() < 0.8 {
                        edges.push((u, n, 1.0));
                    }
                }
            }
            let graph = Graph::from_edges((SIDE * SIDE) as usize, edges);
            let zones = graph.components().len() + 3;
            let partition = Partition::random(&graph, zones, &mut rng).unwrap();
            let mut test = LeaveTest::new(graph.len());
            for unit in 0..graph.len() as u32 {
                let zone = partition.zone_of[unit as usize];
                let rest = |u: u32| u != unit && partition.zone_of[u as usize] == zone;
                let inner = graph.edges().filter(|&(a, b, _)| rest(a) && rest(b));
                let whole = Graph::from_edges(graph.len(), inner);
                let pieces = whole.components().iter().filter(|p| rest(p[0])).count();
                assert_eq!(test.can_leave(&graph, &partition, unit), pieces == 1, "unit {unit}");
                if pieces == 1 { yes += 1 } else { no += 1 }
            }
        }
        assert!(yes > 100 && no > 100, "both answers are tested: {yes} {no}");
    }
}
