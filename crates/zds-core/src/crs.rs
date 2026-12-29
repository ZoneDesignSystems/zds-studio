//! Coordinate reference systems, identified by EPSG code where possible.

use crate::error::{Error, input};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crs {
    pub epsg: Option<i32>,
    /// Well-known text definition.
    pub wkt: String,
}

impl Crs {
    pub fn from_epsg(code: i32) -> Result<Self, Error> {
        match u16::try_from(code).ok().and_then(definition) {
            Some(def) => Ok(Self { epsg: Some(code), wkt: def.wkt.to_owned() }),
            None => input(format!("EPSG:{code} is not a known coordinate system")),
        }
    }

    /// Reads `EPSG:27700` or `27700`.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let digits = text.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
        match digits.parse() {
            Ok(code) => Self::from_epsg(code),
            Err(_) => input(format!("{text} is not an EPSG code, such as EPSG:27700")),
        }
    }

    /// Takes the text of a `.prj` file. The original text is kept.
    pub fn from_wkt(wkt: &str) -> Self {
        let wkt = wkt.trim().to_owned();
        let code = || esri_code(wkt.split('"').nth(1)?);
        Self { epsg: declared_code(&wkt).or_else(code).or_else(|| official_code(&wkt)), wkt }
    }

    /// Reads the PROJJSON that GeoParquet uses.
    pub fn from_projjson(json: &serde_json::Value) -> Option<Self> {
        let id = json.get("id")?;
        let code = id.get("code")?;
        match id.get("authority")?.as_str()? {
            "EPSG" => Self::from_epsg(code.as_i64().or_else(|| code.as_str()?.parse().ok())?.try_into().ok()?).ok(),
            "OGC" if code.as_str() == Some("CRS84") => Self::from_epsg(4326).ok(),
            _ => None,
        }
    }

    /// The PROJJSON that GeoParquet needs, which holds the whole definition.
    /// Known for common national systems and for UTM on WGS 84.
    pub fn to_projjson(&self) -> Option<serde_json::Value> {
        let code = self.epsg?;
        let mut known: serde_json::Value = serde_json::from_str(include_str!("projjson.json")).expect("valid JSON");
        if let Some(found) = known.get_mut(code.to_string()) {
            return Some(found.take());
        }
        let (zone, south) = match code {
            32601..=32660 => (code - 32600, false),
            32701..=32760 => (code - 32700, true),
            _ => return None,
        };
        let mut utm = known["utm"].take();
        let name = format!("UTM zone {zone}{}", if south { 'S' } else { 'N' });
        utm["name"] = format!("WGS 84 / {name}").into();
        utm["id"]["code"] = code.into();
        utm["conversion"]["name"] = name.into();
        utm["conversion"]["parameters"][1]["value"] = (6 * zone - 183).into();
        utm["conversion"]["parameters"][4]["value"] = (if south { 10_000_000 } else { 0 }).into();
        Some(utm)
    }

    /// Whether positions are longitude and latitude.
    pub(crate) fn is_geographic(&self) -> bool {
        self.wkt.starts_with("GEOG")
    }

    /// Metres in the unit of a system on a plane, as its text gives it.
    pub(crate) fn metres(&self) -> Option<f64> {
        if !self.wkt.starts_with("PROJ") {
            return None;
        }
        // The unit of angles comes first, inside the system it is based on.
        let unit = &self.wkt[self.wkt.rfind("UNIT[")?..];
        let number = unit.split(',').nth(1)?.trim();
        number.trim_end_matches(']').parse().ok().filter(|m| *m > 0.0)
    }

    pub fn label(&self) -> String {
        let name = self.wkt.split('"').nth(1).unwrap_or("unnamed");
        match self.epsg {
            Some(code) => format!("EPSG:{code} ({name})"),
            None => name.to_owned(),
        }
    }
}

/// A known coordinate system, made by `build.rs` from the crs-definitions library.
pub(crate) struct Definition {
    code: u16,
    pub wkt: &'static str,
    pub proj4: &'static str,
}

/// In order of their codes.
static DEFINITIONS: &[Definition] = include!(concat!(env!("OUT_DIR"), "/definitions.rs"));

pub(crate) fn definition(code: u16) -> Option<&'static Definition> {
    DEFINITIONS.binary_search_by_key(&code, |d| d.code).ok().map(|found| &DEFINITIONS[found])
}

/// The code of the whole definition, which is the one that closes the text.
fn declared_code(wkt: &str) -> Option<i32> {
    let compact: String = wkt.chars().filter(|c| !c.is_whitespace() && *c != '"').collect();
    let start = compact.rfind("[EPSG,")? + "[EPSG,".len();
    let (digits, rest) = compact[start..].split_at(compact[start..].find(']')?);
    if rest == "]]" { digits.parse().ok() } else { None }
}

/// The code of a system that is given by its full official name only, such as
/// "OSGB 1936 / British National Grid". Names that several systems share are
/// left alone.
fn official_code(wkt: &str) -> Option<i32> {
    let start = |wkt: &str| Some((wkt.split('[').next()?.trim().to_owned(), wkt.split('"').nth(1)?.to_owned()));
    let wanted = start(wkt)?;
    let mut found = DEFINITIONS.iter().filter(|d| start(d.wkt).as_ref() == Some(&wanted)).map(|d| d.code);
    let code = found.next()?;
    found.next().is_none().then_some(code.into())
}

/// ESRI `.prj` files carry names instead of codes; these are common ones.
fn esri_code(name: &str) -> Option<i32> {
    if let Some(zone) = name.strip_prefix("WGS_1984_UTM_Zone_") {
        let number: i32 = zone.trim_end_matches(['N', 'S']).parse().ok()?;
        return Some(number + if zone.ends_with('S') { 32700 } else { 32600 });
    }
    Some(match name {
        "GCS_WGS_1984" => 4326,
        "WGS_1984_Web_Mercator_Auxiliary_Sphere" => 3857,
        "British_National_Grid" => 27700,
        "Greek_Grid" => 2100,
        "ETRS_1989_LAEA" => 3035,
        "TM65_Irish_Grid" => 29902,
        "IRENET95_Irish_Transverse_Mercator" => 2157,
        _ => return None,
    })
}
