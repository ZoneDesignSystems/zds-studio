//! Preparing maps for the screen. Nothing here affects results: zone design
//! always uses the original coordinates.

use crate::{contiguity::Segment, crs::definition, error::{Error, input}, geometry::{bounds, inner_point}, graph::Graph, layer::Layer};
use proj4rs::{Proj, adaptors::transform_vertex_2d};
use std::fmt::Write;

pub struct Display {
    /// Feature collection whose feature ids are unit positions, from 0.
    pub geojson: String,
    /// False when the coordinate system is unknown, so the map is drawn at an
    /// arbitrary place and cannot be laid over a street map.
    pub located: bool,
    /// West, south, east, north.
    pub bounds: [f64; 4],
}

pub(crate) type Place = Box<dyn Fn([f64; 2]) -> Option<[f64; 2]>>;

/// Turns the map's coordinates into longitude and latitude, and says whether
/// these are its real place.
pub(crate) fn placer(layer: &Layer) -> (bool, Place) {
    let projection = layer
        .crs
        .as_ref()
        .and_then(|c| definition(u16::try_from(c.epsg?).ok()?))
        .and_then(|def| Proj::from_proj_string(def.proj4).ok());
    let located = projection.is_some();
    let place: Place = match projection {
        Some(from) => {
            let to = Proj::from_proj_string("+proj=longlat +datum=WGS84 +no_defs").expect("a valid definition");
            let geographic = from.is_latlong();
            Box::new(move |[x, y]| {
                let point = if geographic { (x.to_radians(), y.to_radians()) } else { (x, y) };
                let (lon, lat) = transform_vertex_2d(&from, &to, point).ok()?;
                Some([lon.to_degrees(), lat.to_degrees()])
            })
        }
        None => {
            // Shrink the map into two degrees on the equator, where a web map
            // hardly distorts it.
            let [min_x, min_y, max_x, max_y] = bounds(&layer.shapes);
            let scale = 2.0 / (max_x - min_x).max(max_y - min_y);
            Box::new(move |[x, y]| {
                Some([(x - (min_x + max_x) / 2.0) * scale, (y - (min_y + max_y) / 2.0) * scale])
            })
        }
    };
    let real = move |point| place(point).filter(|p: &[f64; 2]| p[0].abs() <= 180.0 && p[1].abs() <= 90.0);
    (located, Box::new(real))
}

const MISPLACED: &str = "the coordinates do not fit the map's coordinate system; choose the right one";

pub fn display(layer: &Layer) -> Result<Display, Error> {
    let (located, place) = placer(layer);
    let mut geojson = String::from(r#"{"type":"FeatureCollection","features":["#);
    let mut box_ = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (id, shape) in layer.shapes.iter().enumerate() {
        let comma = if id > 0 { "," } else { "" };
        let _ = write!(geojson, r#"{comma}{{"type":"Feature","id":{id},"properties":{{}},"geometry":{{"type":"MultiPolygon","coordinates":["#);
        for (i, polygon) in shape.iter().enumerate() {
            geojson.push_str(if i > 0 { ",[" } else { "[" });
            for (j, ring) in polygon.iter().enumerate() {
                geojson.push_str(if j > 0 { ",[" } else { "[" });
                for (k, &point) in ring.iter().enumerate() {
                    let Some([lon, lat]) = place(point) else {
                        return input(MISPLACED);
                    };
                    box_ = [box_[0].min(lon), box_[1].min(lat), box_[2].max(lon), box_[3].max(lat)];
                    let comma = if k > 0 { "," } else { "" };
                    let _ = write!(geojson, "{comma}[{lon:.6},{lat:.6}]");
                }
                geojson.push(']');
            }
            geojson.push(']');
        }
        geojson.push_str("]}}");
    }
    geojson.push_str("]}");
    Ok(Display { geojson, located, bounds: box_ })
}

/// Longitude and latitude of a point inside each unit, for drawing links.
pub fn centres(layer: &Layer) -> Result<Vec<[f64; 2]>, Error> {
    let (_, place) = placer(layer);
    layer.shapes.iter().map(|shape| place(inner_point(shape)).ok_or_else(|| Error::Input(MISPLACED.into()))).collect()
}

/// Feature collection of lines, one feature for each list that is not empty,
/// and whether its place is real. `properties` gives the text of a JSON object.
pub(crate) fn display_lines(layer: &Layer, lines: &[Vec<Segment>], properties: impl Fn(usize) -> String) -> Result<(bool, String), Error> {
    let (located, place) = placer(layer);
    let mut features = Vec::new();
    for (i, line) in lines.iter().enumerate().filter(|(_, line)| !line.is_empty()) {
        let mut parts = Vec::with_capacity(line.len());
        for &(p, q) in line {
            let (Some([a, b]), Some([c, d])) = (place(p), place(q)) else { return input(MISPLACED) };
            parts.push(format!("[[{a:.6},{b:.6}],[{c:.6},{d:.6}]]"));
        }
        features.push(format!(
            r#"{{"type":"Feature","id":{i},"properties":{},"geometry":{{"type":"MultiLineString","coordinates":[{}]}}}}"#,
            properties(i), parts.join(",")
        ));
    }
    Ok((located, format!(r#"{{"type":"FeatureCollection","features":[{}]}}"#, features.join(","))))
}

/// Gives each zone one of `colours` colours so that zones that touch differ,
/// wherever that is possible. `zone_of` holds a zone number for each unit.
pub fn zone_colours(graph: &Graph, zone_of: &[u32], zones: usize, colours: usize) -> Vec<u8> {
    let mut around = vec![Vec::new(); zones];
    for (a, b, _) in graph.edges() {
        let (a, b) = (zone_of[a as usize] as usize, zone_of[b as usize] as usize);
        if a != b {
            around[a].push(b);
            around[b].push(a);
        }
    }
    around.iter_mut().for_each(|zones| {
        zones.sort_unstable();
        zones.dedup();
    });
    // Zones with the most neighbours choose first; ties go to the least used
    // colour, to spread colours evenly.
    let mut order: Vec<usize> = (0..zones).collect();
    order.sort_by_key(|&z| std::cmp::Reverse(around[z].len()));
    let mut chosen = vec![None; zones];
    let mut used = vec![0; colours];
    for zone in order {
        let mut clashes = vec![0; colours];
        around[zone].iter().filter_map(|&n| chosen[n]).for_each(|c: usize| clashes[c] += 1);
        let best = (0..colours).min_by_key(|&c| (clashes[c], used[c])).expect("at least one colour");
        chosen[zone] = Some(best);
        used[best] += 1;
    }
    chosen.into_iter().map(|c| c.expect("every zone chose") as u8).collect()
}
