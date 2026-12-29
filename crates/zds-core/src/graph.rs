//! Undirected contiguity graph stored in compressed sparse row form.

use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Graph {
    offsets: Vec<usize>,
    neighbours: Vec<u32>,
    /// Shared border length of each neighbour entry (0 for corner contacts and
    /// for links added between islands).
    borders: Vec<f64>,
}

impl Graph {
    /// Builds a graph from `(a, b, border length)` edges. Repeated edges are
    /// merged and their lengths added; self-loops are ignored.
    pub fn from_edges(units: usize, edges: impl IntoIterator<Item = (u32, u32, f64)>) -> Self {
        let mut merged: BTreeMap<(u32, u32), f64> = BTreeMap::new();
        for (a, b, border) in edges {
            assert!((a as usize) < units && (b as usize) < units, "edge outside graph");
            if a != b {
                *merged.entry((a, b)).or_default() += border;
                *merged.entry((b, a)).or_default() += border;
            }
        }
        let mut offsets = vec![0; units + 1];
        for &(a, _) in merged.keys() {
            offsets[a as usize + 1] += 1;
        }
        for i in 0..units {
            offsets[i + 1] += offsets[i];
        }
        // BTreeMap order is (a, b), which is exactly the row order needed.
        let (neighbours, borders) = merged.iter().map(|(&(_, b), &w)| (b, w)).unzip();
        Self { offsets, neighbours, borders }
    }

    pub fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn neighbours(&self, unit: u32) -> &[u32] {
        &self.neighbours[self.offsets[unit as usize]..self.offsets[unit as usize + 1]]
    }

    pub fn has_edge(&self, a: u32, b: u32) -> bool {
        // Each row is in ascending order.
        self.neighbours(a).binary_search(&b).is_ok()
    }

    /// Neighbours of `unit` with the length of border shared with each.
    pub fn borders(&self, unit: u32) -> impl Iterator<Item = (u32, f64)> + '_ {
        let range = self.offsets[unit as usize]..self.offsets[unit as usize + 1];
        self.neighbours[range.clone()].iter().copied().zip(self.borders[range].iter().copied())
    }

    /// Every edge once, as `(a, b, border)` with `a < b`.
    pub fn edges(&self) -> impl Iterator<Item = (u32, u32, f64)> + '_ {
        (0..self.len() as u32)
            .flat_map(move |a| self.borders(a).filter(move |&(b, _)| a < b).map(move |(b, w)| (a, b, w)))
    }

    pub fn edge_count(&self) -> usize {
        self.neighbours.len() / 2
    }

    /// Connected pieces, largest first; units within a piece are ascending.
    pub fn components(&self) -> Vec<Vec<u32>> {
        let mut seen = vec![false; self.len()];
        let mut pieces = Vec::new();
        for start in 0..self.len() as u32 {
            if std::mem::replace(&mut seen[start as usize], true) {
                continue;
            }
            let mut piece = vec![start];
            let mut next = 0;
            while next < piece.len() {
                for &n in self.neighbours(piece[next]) {
                    if !std::mem::replace(&mut seen[n as usize], true) {
                        piece.push(n);
                    }
                }
                next += 1;
            }
            piece.sort_unstable();
            pieces.push(piece);
        }
        pieces.sort_by_key(|p| (std::cmp::Reverse(p.len()), p[0]));
        pieces
    }
}
