//! Polygon shapes and their well-known binary (WKB) and GeoPackage encodings.

use crate::error::{Error, input};

/// A closed ring: the first and last points are equal.
pub type Ring = Vec<[f64; 2]>;
/// One or more polygons, each an outer ring followed by its holes.
pub type Shape = Vec<Vec<Ring>>;

/// Groups loose rings into polygons. Outer rings become counter-clockwise and
/// holes clockwise. A hole belongs to the smallest outer ring around it.
pub fn assemble(outers: Vec<Ring>, holes: Vec<Ring>) -> Shape {
    let mut shape: Shape = outers.into_iter().map(|r| vec![oriented(r, true)]).collect();
    for hole in holes {
        let home = shape
            .iter()
            .enumerate()
            .filter(|(_, polygon)| {
                // Holes may touch the outer ring, so go by most of the points.
                let inside = hole.iter().filter(|&&p| contains(&polygon[0], p)).count();
                2 * inside > hole.len()
            })
            .min_by(|a, b| signed_area(&a.1[0]).abs().total_cmp(&signed_area(&b.1[0]).abs()))
            .map(|(i, _)| i);
        match home {
            Some(i) => shape[i].push(oriented(hole, false)),
            None => shape.push(vec![oriented(hole, true)]),
        }
    }
    shape
}

fn signed_area(ring: &Ring) -> f64 {
    let Some(&[ox, oy]) = ring.first() else { return 0.0 };
    ring.windows(2).map(|w| (w[0][0] - ox) * (w[1][1] - oy) - (w[1][0] - ox) * (w[0][1] - oy)).sum::<f64>() / 2.0
}

fn oriented(mut ring: Ring, counter_clockwise: bool) -> Ring {
    if (signed_area(&ring) > 0.0) != counter_clockwise {
        ring.reverse();
    }
    ring
}

fn contains(ring: &Ring, [x, y]: [f64; 2]) -> bool {
    ring.windows(2).fold(false, |inside, w| {
        let ([ax, ay], [bx, by]) = (w[0], w[1]);
        inside ^ ((ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax)
    })
}

/// The centre of gravity of a whole shape, and its area. Holes count against both.
pub fn centroid(shape: &Shape) -> ([f64; 2], f64) {
    let Some(&[ox, oy]) = shape.iter().flatten().flatten().next() else { return ([f64::NAN; 2], 0.0) };
    let (mut x, mut y, mut twice) = (0.0, 0.0, 0.0);
    // Holes run the other way round, so they subtract by themselves.
    for w in shape.iter().flatten().flat_map(|ring| ring.windows(2)) {
        let ([ax, ay], [bx, by]) = ([w[0][0] - ox, w[0][1] - oy], [w[1][0] - ox, w[1][1] - oy]);
        let cross = ax * by - bx * ay;
        x += (ax + bx) * cross;
        y += (ay + by) * cross;
        twice += cross;
    }
    if twice == 0.0 { ([ox, oy], 0.0) } else { ([ox + x / (3.0 * twice), oy + y / (3.0 * twice)], twice / 2.0) }
}

/// A point well inside a shape, to stand for it on a map: the centre of its
/// largest polygon or, if that lies outside, the middle of the widest stretch
/// at the same height.
pub fn inner_point(shape: &Shape) -> [f64; 2] {
    let Some(polygon) = shape.iter().max_by(|a, b| signed_area(&a[0]).abs().total_cmp(&signed_area(&b[0]).abs())) else {
        return [f64::NAN; 2];
    };
    let outer = &polygon[0];
    let [ox, oy] = outer[0];
    let (mut x, mut y, mut twice) = (0.0, 0.0, 0.0);
    for w in outer.windows(2) {
        let ([ax, ay], [bx, by]) = ([w[0][0] - ox, w[0][1] - oy], [w[1][0] - ox, w[1][1] - oy]);
        let cross = ax * by - bx * ay;
        x += (ax + bx) * cross;
        y += (ay + by) * cross;
        twice += cross;
    }
    if twice == 0.0 {
        return outer[0];
    }
    let centre = [ox + x / (3.0 * twice), oy + y / (3.0 * twice)];
    if contains(outer, centre) && !polygon[1..].iter().any(|hole| contains(hole, centre)) {
        return centre;
    }
    let y = centre[1];
    let mut crossings: Vec<f64> = polygon
        .iter()
        .flat_map(|ring| ring.windows(2))
        .filter(|w| (w[0][1] > y) != (w[1][1] > y))
        .map(|w| (w[1][0] - w[0][0]) * (y - w[0][1]) / (w[1][1] - w[0][1]) + w[0][0])
        .collect();
    crossings.sort_by(f64::total_cmp);
    let widest = crossings.chunks_exact(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
    widest.map_or(centre, |c| [(c[0] + c[1]) / 2.0, y])
}

/// Bounds as `[min x, min y, max x, max y]`.
pub fn bounds<'a>(shapes: impl IntoIterator<Item = &'a Shape>) -> [f64; 4] {
    let start = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    shapes.into_iter().flatten().flatten().flatten().fold(start, |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    })
}

pub fn to_wkb(shape: &Shape) -> Vec<u8> {
    let mut out = vec![1];
    let count = |out: &mut Vec<u8>, n: usize| out.extend((n as u32).to_le_bytes());
    out.extend(6u32.to_le_bytes());
    count(&mut out, shape.len());
    for polygon in shape {
        out.push(1);
        out.extend(3u32.to_le_bytes());
        count(&mut out, polygon.len());
        for ring in polygon {
            count(&mut out, ring.len());
            for v in ring.iter().flatten() {
                out.extend(v.to_le_bytes());
            }
        }
    }
    out
}

/// Reads a polygon or multipolygon, ignoring any Z and M values.
/// A polygon from its outer ring and then its holes, each made to run the right way.
pub(crate) fn polygon(rings: Vec<Ring>) -> Vec<Ring> {
    rings.into_iter().enumerate().map(|(i, ring)| oriented(ring, i == 0)).collect()
}

/// Repeats the first point at the end if a file left that out.
pub(crate) fn close(mut ring: Ring) -> Ring {
    if ring.first() != ring.last() {
        ring.extend(ring.first().copied());
    }
    ring
}

pub fn from_wkb(bytes: &[u8]) -> Result<Shape, Error> {
    let mut reader = Wkb { bytes, little: true };
    let (kind, dims) = reader.header()?;
    let mut polygons = Vec::new();
    match kind {
        3 => polygons.push(reader.polygon(dims)?),
        6 => {
            for _ in 0..reader.u32()? {
                match reader.header()? {
                    (3, dims) => polygons.push(reader.polygon(dims)?),
                    _ => return input("a multipolygon contains something other than polygons"),
                }
            }
        }
        other => return input(format!("expected polygons but found geometry type {other}")),
    }
    let mut shape = Shape::new();
    for rings in polygons {
        if rings.iter().any(|r| r.first() != r.last()) {
            return input("a polygon ring is not closed");
        }
        if !rings.is_empty() {
            shape.push(polygon(rings));
        }
    }
    if shape.is_empty() { input("empty geometry") } else { Ok(shape) }
}

struct Wkb<'a> {
    bytes: &'a [u8],
    little: bool,
}

impl Wkb<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let Some((head, rest)) = self.bytes.split_first_chunk::<N>() else {
            return input("a geometry is cut short");
        };
        self.bytes = rest;
        let mut head = *head;
        if !self.little {
            head.reverse();
        }
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    /// Geometry type and number of dimensions, for ISO and extended WKB.
    fn header(&mut self) -> Result<(u32, usize), Error> {
        self.little = self.take::<1>()?[0] == 1;
        let code = self.u32()?;
        if code & 0x2000_0000 != 0 {
            self.u32()?; // embedded reference system
        }
        let flags = [code & 0x8000_0000 != 0, code & 0x4000_0000 != 0].iter().filter(|&&f| f).count();
        let code = code & 0x0FFF_FFFF;
        let extra = match code / 1000 {
            0 => flags,
            1 | 2 => 1,
            _ => 2,
        };
        Ok((code % 1000, 2 + extra))
    }

    fn polygon(&mut self, dims: usize) -> Result<Vec<Ring>, Error> {
        let rings = self.u32()?;
        (0..rings)
            .map(|_| {
                let points = self.u32()?;
                (0..points)
                    .map(|_| {
                        let point = [f64::from_le_bytes(self.take()?), f64::from_le_bytes(self.take()?)];
                        for _ in 2..dims {
                            self.take::<8>()?;
                        }
                        Ok(point)
                    })
                    .collect()
            })
            .collect()
    }
}

pub fn to_gpkg(shape: &Shape, srs_id: i32) -> Vec<u8> {
    // "GP", version 0, little-endian with an x/y envelope.
    let mut out = vec![b'G', b'P', 0, 0b0000_0011];
    out.extend(srs_id.to_le_bytes());
    let [min_x, min_y, max_x, max_y] = bounds([shape]);
    for v in [min_x, max_x, min_y, max_y] {
        out.extend(v.to_le_bytes());
    }
    out.extend(to_wkb(shape));
    out
}

pub fn from_gpkg(bytes: &[u8]) -> Result<Shape, Error> {
    if bytes.len() < 8 || &bytes[..2] != b"GP" {
        return input("not a GeoPackage geometry");
    }
    let envelope = match (bytes[3] >> 1) & 7 {
        0 => 0,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return input("not a GeoPackage geometry"),
    };
    from_wkb(bytes.get(8 + envelope..).unwrap_or_default())
}
