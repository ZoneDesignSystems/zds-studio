//! Maps in GeoJSON, the format that most web services for boundaries give.

use crate::{
    crs::Crs,
    error::{Error, input},
    geometry::{Ring, Shape, close, polygon},
    layer::Parts,
    table::{Column, Value},
};
use serde::{Deserialize, Deserializer, de::{MapAccess, Visitor}};
use std::{collections::HashMap, fs, path::Path};

#[derive(Deserialize)]
struct Collection {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    features: Vec<Feature>,
    /// Not in the present standard, but still written for national systems.
    #[serde(default)]
    crs: Option<serde_json::Value>,
    /// Said by ArcGIS services, here or among the properties, when they left areas out.
    #[serde(default, rename = "exceededTransferLimit")]
    cut_short: bool,
    #[serde(default)]
    properties: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Feature {
    geometry: Option<Geometry>,
    #[serde(default)]
    properties: Option<Properties>,
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Polygon(Vec<Vec<Position>>),
    MultiPolygon(Vec<Vec<Vec<Position>>>),
    #[serde(untagged)]
    Other(serde_json::Value),
}

/// Longitude or easting, latitude or northing, and perhaps a height.
type Position = Vec<f64>;

/// The properties in the order of the file.
struct Properties(Vec<(String, serde_json::Value)>);

impl<'de> Deserialize<'de> for Properties {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct InOrder;
        impl<'de> Visitor<'de> for InOrder {
            type Value = Properties;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "the properties of an area")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Properties, A::Error> {
                let mut all = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    all.push(entry);
                }
                Ok(Properties(all))
            }
        }
        from.deserialize_map(InOrder)
    }
}

pub(crate) fn read(path: &Path) -> Result<Parts, Error> {
    let bytes = fs::read(path)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let map: Collection = serde_json::from_slice(bytes).map_err(|e| Error::Input(format!("the GeoJSON could not be read: {e}")))?;
    if map.kind != "FeatureCollection" {
        return input(format!("expected a GeoJSON FeatureCollection but found {}", map.kind));
    }
    if map.cut_short || map.properties.is_some_and(|p| p["exceededTransferLimit"] == true) {
        return input("this file holds only part of the map: the service that made it says that it reached its limit");
    }
    let (mut shapes, mut columns) = (Vec::new(), Vec::<Column>::new());
    let mut place = HashMap::new();
    for (row, feature) in map.features.into_iter().enumerate() {
        let polygons = match feature.geometry {
            Some(Geometry::Polygon(one)) => vec![one],
            Some(Geometry::MultiPolygon(many)) => many,
            Some(Geometry::Other(other)) => return input(format!("row {} is not a polygon ({})", row + 1, other["type"].as_str().unwrap_or("unknown"))),
            None => return input(format!("row {} has no shape", row + 1)),
        };
        let mut shape = Shape::new();
        for rings in polygons.into_iter().filter(|rings| !rings.is_empty()) {
            shape.push(polygon(rings.into_iter().map(|r| ring(r, row)).collect::<Result<_, _>>()?));
        }
        if shape.is_empty() {
            return input(format!("row {} has no shape", row + 1));
        }
        shapes.push(shape);
        for (name, value) in feature.properties.map_or(vec![], |p| p.0) {
            let at = *place.entry(name).or_insert_with_key(|name| {
                columns.push(Column { name: name.clone(), values: Vec::new() });
                columns.len() - 1
            });
            // Areas may lack a property that others have.
            columns[at].values.resize(row, Value::Missing);
            columns[at].values.push(cell(value));
        }
    }
    columns.iter_mut().for_each(|c| c.values.resize(shapes.len(), Value::Missing));
    let crs = match map.crs {
        None => Some(Crs::from_epsg(4326)?),
        Some(crs) => crs["properties"]["name"].as_str().and_then(named),
    };
    Ok((shapes, columns, crs))
}

fn ring(positions: Vec<Position>, row: usize) -> Result<Ring, Error> {
    let bad = || Error::Input(format!("row {} has a position without two coordinates", row + 1));
    let points = positions.iter().map(|p| Ok([*p.first().ok_or_else(bad)?, *p.get(1).ok_or_else(bad)?])).collect::<Result<_, Error>>()?;
    Ok(close(points))
}

/// Reads `EPSG:27700`, `urn:ogc:def:crs:EPSG::27700` and `urn:ogc:def:crs:OGC:1.3:CRS84`.
fn named(name: &str) -> Option<Crs> {
    let code = name.rsplit([':', '/']).next()?;
    if code == "CRS84" { Crs::from_epsg(4326).ok() } else { Crs::from_epsg(code.parse().ok()?).ok() }
}

fn cell(value: serde_json::Value) -> Value {
    use serde_json::Value as Json;
    match value {
        Json::Null => Value::Missing,
        Json::Bool(v) => Value::Integer(i64::from(v)),
        Json::Number(v) => v.as_i64().map(Value::Integer).or(v.as_f64().map(Value::Number)).unwrap_or(Value::Missing),
        Json::String(s) if s.trim().is_empty() => Value::Missing,
        Json::String(s) => Value::Text(s.trim().to_owned()),
        other => Value::Text(other.to_string()),
    }
}
