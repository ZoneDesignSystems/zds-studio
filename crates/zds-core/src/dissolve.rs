//! Merging the shapes of areas into the shapes of their zones.

use crate::geometry::{Ring, Shape, bounds};
use i_overlay::{
    core::{fill_rule::FillRule, overlay::IntOverlayOptions, simplify::Simplify},
    i_float::int::point::IntPoint,
};
use rayon::prelude::*;
use std::collections::HashMap;

/// One shape for each zone. Corners keep the exact coordinates they have in
/// `shapes`, and zones that touch keep the same corners along their border, so
/// no gaps open between them. Gaps and overlaps already in the map stay gaps,
/// and are merged, respectively.
pub fn dissolve(shapes: &[Shape], zone_of: &[u32], zones: usize) -> Vec<Shape> {
    // Merging works on whole numbers. This grid is about a billionth of the
    // map's extent: under a millimetre for a map the size of England.
    let [min_x, min_y, max_x, max_y] = bounds(shapes);
    let middle = [(min_x + max_x) / 2.0, (min_y + max_y) / 2.0];
    let cell = ((max_x - min_x).max(max_y - min_y) / f64::from(1 << 30)).max(f64::MIN_POSITIVE);
    let snap = |p: [f64; 2]| {
        IntPoint::<i32>::new(((p[0] - middle[0]) / cell).round() as i32, ((p[1] - middle[1]) / cell).round() as i32)
    };
    let mut corners: HashMap<(i32, i32), [f64; 2]> = HashMap::new();
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); zones];
    for (unit, shape) in shapes.iter().enumerate() {
        members[zone_of[unit] as usize].push(unit);
        for &p in shape.iter().flatten().flatten() {
            let q = snap(p);
            corners.entry((q.x, q.y)).or_insert(p);
        }
    }
    let restore = |p: IntPoint<i32>| {
        let exact = corners.get(&(p.x, p.y)).copied();
        exact.unwrap_or_else(|| [middle[0] + f64::from(p.x) * cell, middle[1] + f64::from(p.y) * cell])
    };
    let options = IntOverlayOptions { preserve_output_collinear: true, ogc: true, ..Default::default() };
    members
        .par_iter()
        .map(|units| {
            let rings: Vec<Vec<IntPoint<i32>>> = units
                .iter()
                .flat_map(|&u| shapes[u].iter().flatten())
                .map(|ring| ring[..ring.len().saturating_sub(1)].iter().map(|&p| snap(p)).collect())
                .collect();
            let merged: Shape = rings
                .simplify(FillRule::NonZero, options)
                .into_iter()
                .map(|polygon| {
                    let close = |ring: Vec<IntPoint<i32>>| -> Ring {
                        let mut ring: Ring = ring.into_iter().map(restore).collect();
                        ring.extend(ring.first().copied());
                        ring
                    };
                    polygon.into_iter().map(close).collect()
                })
                .collect();
            // Only areas without any extent vanish; keep them as they were.
            if merged.is_empty() { units.iter().flat_map(|&u| shapes[u].clone()).collect() } else { merged }
        })
        .collect()
}
