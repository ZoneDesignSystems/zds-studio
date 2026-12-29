//! Which units touch, and for how much of their border.

use crate::{error::{Error, input}, graph::Graph, geometry::Ring};
use rstar::{AABB, RTree, primitives::{GeomWithData, Rectangle}};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// Units must share a stretch of border.
    Rook,
    /// A single shared vertex is enough.
    Queen,
}

type Key = (i64, i64);
pub(crate) type Segment = ([f64; 2], [f64; 2]);

/// Builds the contiguity graph. `tolerance` is the distance, in map units,
/// under which positions count as equal; `None` uses 1e-7 of the map's extent.
///
/// Borders are matched first by identical segments and then, for segments left
/// unmatched, by overlap, so neighbours digitised with different vertices are
/// still found.
pub fn build_graph(units: &[Vec<Ring>], rule: Rule, tolerance: Option<f64>) -> Result<Graph, Error> {
    let mut edges: Vec<_> = touches(units, rule, tolerance)?.into_iter().map(|(a, b, line)| (a, b, length(line))).collect();
    // Hash maps iterate in random order; sort so length sums are reproducible.
    edges.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
    Ok(Graph::from_edges(units.len(), edges))
}

/// The lines along which chosen pairs of units touch, for drawing. Each pair has
/// its lower number first. A pair that only touches in a point has none.
pub(crate) fn shared_lines(units: &[Vec<Ring>], tolerance: Option<f64>, pairs: &[(u32, u32)]) -> Result<Vec<Vec<Segment>>, Error> {
    let (min, max) = extent(units);
    let tolerance = tolerance.unwrap_or((max[0] - min[0]).max(max[1] - min[1]) * 1e-7);
    let place: HashMap<(u32, u32), usize> = pairs.iter().enumerate().map(|(i, &pair)| (pair, i)).collect();
    // Only the units in question matter, which saves much on large maps.
    let mut wanted = vec![Vec::new(); units.len()];
    for u in pairs.iter().flat_map(|&(a, b)| [a as usize, b as usize]) {
        if wanted[u].is_empty() {
            wanted[u] = units[u].clone();
        }
    }
    let mut lines = vec![Vec::new(); pairs.len()];
    if !pairs.is_empty() {
        for (a, b, line) in touches(&wanted, Rule::Rook, Some(tolerance))? {
            if let Some(&i) = place.get(&(a, b)) {
                lines[i].push(line);
            }
        }
    }
    let key = |l: &Segment| [l.0[0], l.0[1], l.1[0], l.1[1]];
    lines.iter_mut().for_each(|l| l.sort_by(|a, b| key(a).partial_cmp(&key(b)).expect("coordinates are numbers")));
    Ok(lines)
}

/// Every stretch, or point, where two units touch.
fn touches(units: &[Vec<Ring>], rule: Rule, tolerance: Option<f64>) -> Result<Vec<(u32, u32, Segment)>, Error> {
    let (min, max) = extent(units);
    let size = (max[0] - min[0]).max(max[1] - min[1]);
    if !size.is_finite() {
        return input("the map has no usable coordinates");
    }
    let tolerance = tolerance.unwrap_or(size * 1e-7).max(f64::MIN_POSITIVE);
    let key = |p: [f64; 2]| -> Key {
        (((p[0] - min[0]) / tolerance).round() as i64, ((p[1] - min[1]) / tolerance).round() as i64)
    };

    let mut segments: HashMap<(Key, Key), (Segment, Vec<u32>)> = HashMap::new();
    let mut corners: HashMap<Key, Vec<u32>> = HashMap::new();
    for (unit, rings) in units.iter().enumerate() {
        let unit = unit as u32;
        for pair in rings.iter().flat_map(|r| r.windows(2)) {
            let (a, b) = (key(pair[0]), key(pair[1]));
            if a == b {
                continue;
            }
            let owners = &mut segments
                .entry((a.min(b), a.max(b)))
                .or_insert_with(|| ((pair[0], pair[1]), Vec::new()))
                .1;
            if !owners.contains(&unit) {
                owners.push(unit);
            }
            if rule == Rule::Queen {
                let owners = corners.entry(a).or_default();
                if !owners.contains(&unit) {
                    owners.push(unit);
                }
            }
        }
    }

    let mut edges = Vec::new();
    let mut unmatched = Vec::new();
    for (segment, owners) in segments.values() {
        pairs(owners, |a, b| edges.push((a, b, *segment)));
        if owners.len() == 1 {
            let (p, q) = *segment;
            unmatched.push(GeomWithData::new(Rectangle::from_corners(p, q), (*segment, owners[0])));
        }
    }
    const POINT: Segment = ([0.0; 2], [0.0; 2]);
    for owners in corners.values() {
        pairs(owners, |a, b| edges.push((a, b, POINT)));
    }

    let tree = RTree::bulk_load(unmatched);
    let near = 2.0 * tolerance;
    for item in tree.iter() {
        let (segment, unit) = item.data;
        let (p, q) = segment;
        let window = AABB::from_corners(
            [p[0].min(q[0]) - near, p[1].min(q[1]) - near],
            [p[0].max(q[0]) + near, p[1].max(q[1]) + near],
        );
        for other in tree.locate_in_envelope_intersecting(window) {
            let (other_segment, other_unit) = other.data;
            if unit < other_unit {
                let shared = overlap(segment, other_segment, near);
                if length(shared) > 2.0 * near {
                    edges.push((unit, other_unit, shared));
                }
            }
            // A vertex of one unit part-way along the border of another.
            if rule == Rule::Queen
                && unit != other_unit
                && [other_segment.0, other_segment.1].iter().any(|&v| distance(v, segment) <= near)
            {
                edges.push((unit, other_unit, POINT));
            }
        }
    }
    Ok(edges)
}

/// Joins separate pieces of the map by repeatedly linking the smallest piece to
/// its nearest unit elsewhere. Returns the new graph and the links added.
pub fn link_islands(graph: &Graph, units: &[Vec<Ring>]) -> (Graph, Vec<(u32, u32)>) {
    let boxes: Vec<_> = units.iter().map(|u| extent(std::slice::from_ref(u))).collect();
    let gap = |a: u32, b: u32| {
        let ((amin, amax), (bmin, bmax)) = (boxes[a as usize], boxes[b as usize]);
        let axis = |i: usize| (bmin[i] - amax[i]).max(amin[i] - bmax[i]).max(0.0);
        axis(0).hypot(axis(1))
    };
    let mut pieces = graph.components();
    // Detailed coasts have very many points, so they are only searched by index.
    let mut points: HashMap<u32, RTree<[f64; 2]>> = HashMap::new();
    let mut links = Vec::new();
    while pieces.len() > 1 {
        let island = pieces.pop().expect("more than one piece");
        // Bounding-box gaps never exceed true distances, so candidates can be
        // tried nearest first and abandoned once no closer pair is possible.
        let mut candidates: Vec<_> = pieces
            .iter()
            .enumerate()
            .flat_map(|(i, piece)| piece.iter().map(move |&b| (i, b)))
            .flat_map(|(i, b)| island.iter().map(move |&a| (i, a, b)))
            .map(|(i, a, b)| (gap(a, b), a, b, i))
            .collect();
        candidates.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        let mut best = (f64::INFINITY, candidates[0].1, candidates[0].2, candidates[0].3);
        for (bound, a, b, piece) in candidates {
            if bound >= best.0 {
                break;
            }
            let tree = points.entry(b).or_insert_with(|| RTree::bulk_load(units[b as usize].iter().flatten().copied().collect()));
            let d = vertex_distance(&units[a as usize], tree, boxes[b as usize], best.0);
            if d < best.0 {
                best = (d, a, b, piece);
            }
        }
        links.push((best.1, best.2));
        pieces[best.3].extend(island);
        pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));
    }
    let edges = graph.edges().chain(links.iter().map(|&(a, b)| (a, b, 0.0)));
    (Graph::from_edges(graph.len(), edges), links)
}

fn pairs(owners: &[u32], mut found: impl FnMut(u32, u32)) {
    for (i, &a) in owners.iter().enumerate() {
        for &b in &owners[i + 1..] {
            found(a.min(b), a.max(b));
        }
    }
}

fn extent(units: &[Vec<Ring>]) -> ([f64; 2], [f64; 2]) {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in units.iter().flatten().flatten() {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (min, max)
}

fn length((p, q): Segment) -> f64 {
    (q[0] - p[0]).hypot(q[1] - p[1])
}

fn distance(v: [f64; 2], (p, q): Segment) -> f64 {
    let d = [q[0] - p[0], q[1] - p[1]];
    let t = ((v[0] - p[0]) * d[0] + (v[1] - p[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]);
    let t = t.clamp(0.0, 1.0);
    (v[0] - p[0] - t * d[0]).hypot(v[1] - p[1] - t * d[1])
}

/// The stretch along which two segments lie on top of each other. The ends of the
/// shared stretch are always ends of the segments, so those are what is tested.
fn overlap(a: Segment, b: Segment, near: f64) -> Segment {
    let mut ends: Vec<[f64; 2]> = Vec::with_capacity(4);
    ends.extend([b.0, b.1].into_iter().filter(|&v| distance(v, a) <= near));
    ends.extend([a.0, a.1].into_iter().filter(|&v| distance(v, b) <= near));
    let mut longest = (a.0, a.0);
    for (i, &p) in ends.iter().enumerate() {
        for &q in &ends[i + 1..] {
            if length((p, q)) > length(longest) {
                longest = (p, q);
            }
        }
    }
    longest
}

/// Distance from the points of `a` to the nearest of those in `b`, which has the
/// given extent, or `limit` if none is closer.
fn vertex_distance(a: &[Ring], b: &RTree<[f64; 2]>, (min, max): ([f64; 2], [f64; 2]), limit: f64) -> f64 {
    let mut best = limit;
    for p in a.iter().flatten() {
        let axis = |i: usize| (min[i] - p[i]).max(p[i] - max[i]).max(0.0);
        if axis(0).hypot(axis(1)) >= best {
            continue;
        }
        if let Some(q) = b.nearest_neighbor(*p) {
            best = best.min(length((*p, *q)));
        }
    }
    best
}
