//! Boundaries and names of places from the Open Geography portal of the ONS.

use super::web;
use crate::input;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet, HashSet}, path::Path, sync::OnceLock};
use zds_core::{Control, Error};

const SERVICES: &str = "https://services1.arcgis.com/ESMARspQHYMw9BZ9/ArcGIS/rest/services";
/// Records in one answer, set by the service.
const PAGE: usize = 2000;

/// Sizes of areas.
#[derive(Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Level {
    /// Census output areas, about 300 people each. England and Wales.
    OutputAreas,
    /// Lower layer super output areas, about 1,700 people each. England and Wales.
    Lsoa,
    /// Middle layer super output areas, about 8,000 people each. England and Wales.
    Msoa,
    /// Local authority districts and unitary authorities, 361 in the UK.
    Districts,
    /// Counties and unitary authorities, 218 in the UK.
    Counties,
}

impl Level {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::OutputAreas => "Output areas",
            Self::Lsoa => "Small areas (LSOA)",
            Self::Msoa => "Middle areas (MSOA)",
            Self::Districts => "Districts",
            Self::Counties => "Counties and unitary authorities",
        }
    }

    /// Small areas change only with a census.
    fn fixed(self) -> Option<(Edition, &'static str)> {
        let (service, code, name, lookup) = match self {
            Self::OutputAreas => ("OA_2021_EW_BGC_V2_RUC", "OA21CD", "LSOA21NM", "OA21_BUA24_LAD24_RGN24_EW_LUv1"),
            Self::Lsoa => ("LSOA_2021_EW_BSC_V4_RUC", "LSOA21CD", "LSOA21NM", "LSOA21_WD25_LAD25_EW_LU_v2"),
            Self::Msoa => ("MSOA_2021_EW_BSC_V3_RUC", "MSOA21CD", "MSOA21NM", "MSOA21_WD25_LAD25_EW_LU_v3"),
            Self::Districts | Self::Counties => return None,
        };
        Some((Edition { service: service.into(), when: "December 2021".into(), year: 2021, code: code.into(), name: name.into() }, lookup))
    }
}

/// One set of boundaries.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Edition {
    pub service: String,
    pub when: String,
    year: i32,
    /// Fields with the code and the name of each area.
    pub code: String,
    name: String,
}

impl Edition {
    pub(crate) fn address(&self) -> String {
        format!("{SERVICES}/{}/FeatureServer/0", self.service)
    }

    /// Codes and names of all its areas.
    fn areas(&self, control: &Control) -> Result<Vec<(String, String)>, Error> {
        let rows = rows(&self.service, "1=1", &[&self.code, &self.name], control)?;
        Ok(rows.iter().map(|r| (text(r, &self.code), text(r, &self.name))).collect())
    }
}

fn text(row: &Value, field: &str) -> String {
    row[field].as_str().unwrap_or_default().trim().to_owned()
}

fn check(answer: Value) -> Result<Value, Error> {
    match answer["error"]["message"].as_str() {
        Some(message) => input(format!("the ONS boundary service answered: {message}")),
        None => Ok(answer),
    }
}

/// Different rows of a table, in the order of the first field.
fn rows(service: &str, filter: &str, fields: &[&str], control: &Control) -> Result<Vec<Value>, Error> {
    let (url, names) = (format!("{SERVICES}/{service}/FeatureServer/0/query"), fields.join(","));
    let mut all = Vec::new();
    loop {
        let from = all.len().to_string();
        let form = [("where", filter), ("outFields", &names), ("orderByFields", &names), ("returnDistinctValues", "true"), ("returnGeometry", "false"), ("resultOffset", &from), ("f", "json")];
        let answer = check(web::json(&web::post(&url, &form, control)?)?)?;
        let found = answer["features"].as_array().map_or(0, Vec::len);
        all.extend(answer["features"].as_array().into_iter().flatten().map(|f| f["attributes"].clone()));
        if found == 0 || (found < PAGE && answer["exceededTransferLimit"] != true) {
            return Ok(all);
        }
    }
}

/// Text in a question to the service.
fn quoted<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values.into_iter().map(|v| format!("'{}'", v.replace('\'', "''"))).collect::<Vec<_>>().join(",")
}

/// Editions of the boundaries of districts or counties, found in the list of
/// services, so that new ones are known without a new version of the app.
fn editions(level: Level, control: &Control) -> Result<Vec<Edition>, Error> {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    if NAMES.get().is_none() {
        let list = web::json(&web::get(SERVICES, &[("f", "json")], control)?)?;
        let names = list["services"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str().map(str::to_owned)).collect();
        let _ = NAMES.set(names);
    }
    let mut found: Vec<Edition> = NAMES.get().into_iter().flatten().filter_map(|name| edition(level, name)).collect();
    found.sort_by_key(|e| -e.year);
    found.dedup_by_key(|e| e.year);
    if found.is_empty() { input("the ONS list of boundaries has no districts now; try again later") } else { Ok(found) }
}

/// Reads names such as `Local_Authority_Districts_December_2023_Boundaries_UK_BGC`.
fn edition(level: Level, service: &str) -> Option<Edition> {
    let (start, short) = if level == Level::Counties { ("counties_and_unitary_authorities_", "CTYUA") } else { ("local_authority_districts_", "LAD") };
    let plain = service.to_lowercase().replace(['(', ')'], "");
    let rest = plain.strip_prefix(start)?;
    let parts: Vec<&str> = rest.split('_').filter(|p| !p.is_empty()).collect();
    let [month, year, others @ ..] = &parts[..] else { return None };
    // Those for a whole year, for the whole country, with borders simplified a little and without the sea.
    if !month.starts_with("dec") || !others.contains(&"uk") || !others.contains(&"bgc") {
        return None;
    }
    let year: i32 = year.parse().ok().filter(|y| (2015..2100).contains(y))?;
    let field = |end: &str| format!("{short}{}{end}", year % 100);
    Some(Edition { service: service.into(), when: format!("December {year}"), year, code: field("CD"), name: field("NM") })
}

/// A place that the person named, and its districts.
#[derive(Debug, PartialEq)]
pub(crate) struct Place {
    pub title: String,
    /// Names of districts, or a country's letter when it is a whole country.
    districts: BTreeSet<String>,
    counties: BTreeSet<String>,
    country: Option<char>,
}

const COUNTRIES: [(&str, char); 4] = [("England", 'E'), ("Wales", 'W'), ("Scotland", 'S'), ("Northern Ireland", 'N')];
const PLACES: &str = "WD25_LAD25_CTYUA25_RGN25_CTRY25_UK_LU";
const AUTHORITIES: &str = "LAD25_CAUTH25_EN_LU";

/// Finds countries, regions, counties, combined authorities and districts by name.
pub(crate) fn places(names: &[String], control: &Control) -> Result<Vec<Place>, Error> {
    let names = &separate(names);
    if names.iter().all(|n| COUNTRIES.iter().any(|c| c.0.eq_ignore_ascii_case(n.trim()))) {
        return names.iter().map(|n| find_place(n, &[], &[])).collect();
    }
    static TABLES: OnceLock<[Vec<Value>; 2]> = OnceLock::new();
    if TABLES.get().is_none() {
        let tables = [
            rows(PLACES, "1=1", &["LAD25NM", "CTYUA25NM", "RGN25NM", "CTRY25NM"], control)?,
            rows(AUTHORITIES, "1=1", &["LAD25NM", "CAUTH25NM"], control)?,
        ];
        let _ = TABLES.set(tables);
    }
    let [all, authorities] = TABLES.get().expect("just set");
    names.iter().map(|n| find_place(n, all, authorities)).collect()
}

/// Names of several countries together become one each.
fn separate(names: &[String]) -> Vec<String> {
    let several = |name: &str| match name.trim().to_lowercase().as_str() {
        "united kingdom" | "uk" | "the uk" | "the united kingdom" => 4,
        "great britain" => 3,
        "england and wales" => 2,
        _ => 0,
    };
    let mut found: Vec<String> = Vec::new();
    for name in names {
        let parts = match several(name) {
            0 => vec![name.clone()],
            n => COUNTRIES[..n].iter().map(|c| c.0.to_owned()).collect(),
        };
        found.extend(parts.into_iter().filter(|p| !names.contains(p) || p == name));
    }
    found
}

fn find_place(name: &str, all: &[Value], authorities: &[Value]) -> Result<Place, Error> {
    let asked = name.trim();
    if let Some((title, letter)) = COUNTRIES.iter().find(|c| c.0.eq_ignore_ascii_case(asked)) {
        return Ok(Place { title: (*title).into(), districts: BTreeSet::new(), counties: BTreeSet::new(), country: Some(*letter) });
    }
    let (asked, only_authority) = match asked.to_lowercase().strip_suffix("(combined authority)") {
        Some(short) => (short.trim().to_owned(), true),
        None => (asked.to_lowercase(), false),
    };
    let same = |v: &str| v.to_lowercase() == asked;
    // "Bristol" for "Bristol, City of", but not "Newcastle", which could be two.
    let begins = |v: &str| v.to_lowercase().strip_prefix(&asked).is_some_and(|rest| rest.starts_with([',', ' ', '-']));
    // "Hull" is Kingston upon Hull, and not the authority "Hull and East Yorkshire".
    let river = |v: &str| v.to_lowercase().split_once(" upon ").is_some_and(|(_, rest)| rest.strip_prefix(&asked).is_some_and(|more| more.is_empty() || more.starts_with(',')));
    let kinds = [("RGN25NM", "region"), ("LAD25NM", "district"), ("CTYUA25NM", "county"), ("CAUTH25NM", "combined authority")];
    for test in [&same as &dyn Fn(&str) -> bool, &river, &begins] {
        for (field, kind) in kinds {
            if only_authority && field != "CAUTH25NM" {
                continue;
            }
            let table = if field == "CAUTH25NM" { authorities } else { all };
            let mut found: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
            for row in table {
                let value = text(row, field);
                if test(&value) {
                    found.entry(value).or_default().push(row);
                }
            }
            if found.len() > 1 {
                return input(format!("\"{name}\" can be {}; use the one that the person named, or else ask which", found.into_keys().collect::<Vec<_>>().join(" or ")));
            }
            if let Some((title, rows)) = found.pop_first() {
                let districts: BTreeSet<String> = rows.iter().map(|r| text(r, "LAD25NM")).collect();
                let counties = all.iter().filter(|r| districts.contains(&text(r, "LAD25NM"))).map(|r| text(r, "CTYUA25NM")).collect();
                return Ok(Place { title: if field == "LAD25NM" { title } else { format!("{title} ({kind})") }, districts, counties, country: None });
            }
        }
    }
    input(format!("there is no country, region, county, combined authority or district called \"{name}\" in the UK; check the name"))
}

/// Areas of one size in some places.
pub(crate) struct Areas {
    pub edition: Edition,
    /// Their codes, or the first letters of them when whole countries are wanted.
    codes: Result<Vec<String>, Vec<char>>,
    pub count: usize,
    /// Areas that the variables lack.
    unmatched: usize,
}

/// Size of the areas that have these official codes.
pub(crate) fn level_of(codes: &[String]) -> Option<Level> {
    let starts: BTreeSet<&str> = codes.iter().filter_map(|c| {
        let good = c.len() == 9 && c.starts_with(['E', 'W', 'S', 'N']) && c[1..].bytes().all(|b| b.is_ascii_digit());
        good.then(|| &c[..3])
    }).collect();
    let within = |allowed: &[&str]| !starts.is_empty() && starts.iter().all(|s| allowed.contains(s));
    let bad = codes.iter().filter(|c| !starts.iter().any(|s| c.starts_with(s))).count();
    // A few areas without a code do no harm.
    if bad * 20 > codes.len() {
        None
    } else if within(&["E00", "W00"]) {
        Some(Level::OutputAreas)
    } else if within(&["E01", "W01"]) {
        Some(Level::Lsoa)
    } else if within(&["E02", "W02"]) {
        Some(Level::Msoa)
    } else if within(&["E06", "E07", "E08", "E09", "W06", "S12", "N09"]) {
        Some(Level::Districts)
    } else if within(&["E06", "E08", "E09", "E10", "W06", "S12", "N09"]) {
        Some(Level::Counties)
    } else {
        None
    }
}

/// Districts whose code changed when their borders moved a little, by the code
/// before and after. The same place has either, depending on the year.
const RECODED: [(&str, &str); 10] = [
    ("E06000048", "E06000057"), ("E07000097", "E07000242"), ("E07000100", "E07000240"), ("E07000101", "E07000243"), ("E07000104", "E07000241"), ("E08000020", "E08000037"),
    ("S12000015", "S12000047"), ("S12000024", "S12000048"), ("S12000044", "S12000050"), ("S12000046", "S12000049"),
];

/// The other code of a district that has had two.
pub(crate) fn other_code(code: &str) -> Option<&'static str> {
    RECODED.iter().find_map(|(a, b)| if *a == code { Some(*b) } else if *b == code { Some(*a) } else { None })
}

/// Whether these are codes of districts as they were until 2010, such as 00DA.
fn are_old(codes: &[String]) -> bool {
    let old = |c: &String| c.len() == 4 && c[..2].bytes().all(|b| b.is_ascii_digit()) && c[2..].bytes().all(|b| b.is_ascii_uppercase());
    !codes.is_empty() && codes.iter().filter(|c| c.is_ascii() && old(c)).count() * 20 >= codes.len() * 19
}

/// Today's kind of codes for districts with old ones. `None` if these are not old codes.
/// Northern Ireland keeps the old ones, since Nomis has them so for its former districts.
pub(crate) fn renewed(codes: &[String], control: &Control) -> Result<Option<Vec<String>>, Error> {
    if !are_old(codes) {
        return Ok(None);
    }
    const LIST: &str = "Local_Authority_Districts_December_2011_GB_BGC_2022";
    let new: BTreeMap<String, String> = rows(LIST, "1=1", &["lad11cdo", "lad11cd"], control)?.iter().map(|r| (text(r, "lad11cdo"), text(r, "lad11cd"))).collect();
    Ok(Some(codes.iter().map(|c| renew(c, &new)).collect()))
}

fn renew(code: &str, new: &BTreeMap<String, String>) -> String {
    // Census tables have Scotland as 60, and the list has it as 00, with the same letters.
    let listed = code.strip_prefix("60").map_or(code.to_owned(), |letters| format!("00{letters}"));
    new.get(&listed).cloned().unwrap_or_else(|| code.to_owned())
}

/// Whether small areas are those of 2021, from the codes of some of them.
/// `None` for areas that change every few years.
pub(crate) fn are_of_2021(level: Level, codes: &[String], control: &Control) -> Result<Option<bool>, Error> {
    let Some((edition, _)) = level.fixed() else { return Ok(None) };
    let some: Vec<&str> = codes.iter().step_by(codes.len().div_ceil(400).max(1)).map(String::as_str).collect();
    let filter = format!("{} IN ({})", edition.code, quoted(some.iter().copied()));
    let answer = check(web::json(&web::post(&format!("{}/query", edition.address()), &[("where", &filter), ("returnCountOnly", "true"), ("f", "json")], control)?)?)?;
    Ok(Some(answer["count"].as_u64().unwrap_or(0) as usize * 100 >= some.len() * 98))
}

impl Areas {
    /// Codes of small areas of one place. Codes of districts can mean areas of
    /// several years, so those are not asked for one by one.
    pub(crate) fn few(&self) -> Option<&[String]> {
        self.codes.as_deref().ok().filter(|c| ["OA21CD", "LSOA21CD", "MSOA21CD"].contains(&self.edition.code.as_str()) && c.len() <= 4000)
    }
}

/// Finds the boundaries whose codes are those of the variables. `used` holds
/// these codes, with the year they are from, for areas that change over time.
pub(crate) fn areas(level: Level, places: &[Place], countries: &[char], used: Option<(&HashSet<String>, i32)>, control: &Control) -> Result<Areas, Error> {
    let whole = |letters: &[char]| letters.iter().map(|c| format!("'{c}'")).collect::<Vec<_>>().join(",");
    let wanted: Vec<char> = places.iter().filter_map(|p| p.country).collect();
    let letters: Vec<char> = countries.iter().copied().filter(|c| wanted.contains(c)).collect();
    if let Some(out) = COUNTRIES.iter().find(|c| wanted.contains(&c.1) && !countries.contains(&c.1)) {
        return input(format!("these data do not cover {}", out.0));
    }
    if let Some((edition, lookup)) = level.fixed() {
        let names: BTreeSet<&str> = places.iter().flat_map(|p| &p.districts).map(String::as_str).collect();
        if names.is_empty() {
            if level == Level::OutputAreas {
                return input("there are too many output areas in a country; choose a place, or larger areas");
            }
            let filter = format!("SUBSTRING({},1,1) IN ({})", edition.code, whole(&letters));
            let url = format!("{}/query", edition.address());
            let answer = check(web::json(&web::post(&url, &[("where", &filter), ("returnCountOnly", "true"), ("f", "json")], control)?)?)?;
            return Ok(Areas { edition, codes: Err(letters), count: answer["count"].as_u64().unwrap_or(0) as usize, unmatched: 0 });
        }
        let district = if level == Level::OutputAreas { "LAD24NM" } else { "LAD25NM" };
        let mut filter = format!("{district} IN ({})", quoted(names));
        if !letters.is_empty() && !wanted.is_empty() {
            filter += &format!(" OR SUBSTRING({},1,1) IN ({})", edition.code, whole(&letters));
        }
        let codes: BTreeSet<String> = rows(lookup, &filter, &[&edition.code], control)?.iter().map(|r| text(r, &edition.code)).collect();
        if codes.is_empty() {
            return input("there are no such areas in this place; output areas, LSOA and MSOA cover only England and Wales");
        }
        return Ok(Areas { edition, count: codes.len(), codes: Ok(codes.into_iter().collect()), unmatched: 0 });
    }
    let inside = |code: &str, name: &str| {
        let first = code.chars().next().unwrap_or(' ');
        countries.contains(&first)
            && (wanted.contains(&first) || places.iter().any(|p| (if level == Level::Counties { &p.counties } else { &p.districts }).contains(name)))
    };
    let mut choices = editions(level, control)?;
    if let Some((_, year)) = used {
        choices.sort_by_key(|e| ((e.year - year).abs(), -e.year));
    }
    let mut best: Option<Areas> = None;
    // Those nearest in time are likely to fit.
    for edition in choices.into_iter().take(if used.is_some() { 4 } else { 1 }) {
        let codes: Vec<String> = edition.areas(control)?.into_iter().filter(|(code, name)| inside(code, name)).map(|a| a.0).collect();
        let unmatched = used.map_or(0, |(used, _)| codes.iter().filter(|c| !used.contains(*c)).count());
        if !codes.is_empty() && best.as_ref().is_none_or(|b| unmatched < b.unmatched) {
            best = Some(Areas { edition, count: codes.len(), codes: Ok(codes), unmatched });
        }
        if best.as_ref().is_some_and(|b| b.unmatched == 0) {
            break;
        }
    }
    best.map_or_else(|| input("there are no such areas in this place"), Ok)
}

/// Gets the shapes and saves them as GeoJSON. Calls `told` with how many there are so far.
pub(crate) fn save(areas: &Areas, file: &Path, control: &Control, mut told: impl FnMut(usize)) -> Result<(), Error> {
    let edition = &areas.edition;
    let url = format!("{}/query", edition.address());
    let fields = format!("{},{}", edition.code, edition.name);
    let filters: Vec<String> = match &areas.codes {
        Ok(codes) => codes.chunks(400).map(|part| format!("{} IN ({})", edition.code, quoted(part.iter().map(String::as_str)))).collect(),
        Err(letters) => letters.iter().map(|c| format!("{} LIKE '{c}%'", edition.code)).collect(),
    };
    let mut features = Vec::new();
    for filter in &filters {
        let mut got = 0;
        loop {
            let from = got.to_string();
            let form = [("where", filter.as_str()), ("outFields", &fields), ("outSR", "27700"), ("geometryPrecision", "1"), ("orderByFields", &edition.code), ("resultOffset", &from), ("f", "geojson")];
            let mut answer = check(web::json(&web::post(&url, &form, control)?)?)?;
            let Value::Array(part) = answer["features"].take() else { return input("the ONS boundary service gave no shapes") };
            let more = answer["exceededTransferLimit"] == true || answer["properties"]["exceededTransferLimit"] == true || part.len() >= PAGE;
            got += part.len();
            let none = part.is_empty();
            features.extend(part);
            told(features.len());
            if none || !more {
                break;
            }
        }
    }
    if features.len() != areas.count {
        return input(format!("the ONS boundary service gave {} areas instead of {}; try again", features.len(), areas.count));
    }
    let map = json!({ "type": "FeatureCollection", "crs": { "type": "name", "properties": { "name": "EPSG:27700" } }, "features": features });
    std::fs::write(file, map.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> (Vec<Value>, Vec<Value>) {
        let row = |l: &str, c: &str, r: &str| json!({ "LAD25NM": l, "CTYUA25NM": c, "RGN25NM": r, "CTRY25NM": "England" });
        let all = vec![
            row("Leeds", "Leeds", "Yorkshire and The Humber"), row("York", "York", "Yorkshire and The Humber"),
            row("Bristol, City of", "Bristol, City of", "South West"), row("Dudley", "Dudley", "West Midlands"), row("Stafford", "Staffordshire", "West Midlands"),
            row("Newcastle upon Tyne", "Newcastle upon Tyne", "North East"), row("Newcastle-under-Lyme", "Staffordshire", "West Midlands"),
            row("Kingston upon Hull, City of", "Kingston upon Hull, City of", "Yorkshire and The Humber"),
        ];
        (all, vec![json!({ "LAD25NM": "Dudley", "CAUTH25NM": "West Midlands" }), json!({ "LAD25NM": "Leeds", "CAUTH25NM": "West Yorkshire" }), json!({ "LAD25NM": "Kingston upon Hull, City of", "CAUTH25NM": "Hull and East Yorkshire" })])
    }

    #[test]
    fn places_are_found_by_name() {
        let (all, authorities) = table();
        let find = |name: &str| find_place(name, &all, &authorities);
        let districts = |name: &str| find(name).unwrap().districts.into_iter().collect::<Vec<_>>();
        assert_eq!(find("wales").unwrap().country, Some('W'));
        assert_eq!(districts("bristol"), ["Bristol, City of"]);
        assert_eq!(districts("York"), ["York"]);
        assert_eq!(find("Hull").unwrap().title, "Kingston upon Hull, City of");
        assert_eq!(districts("Staffordshire"), ["Newcastle-under-Lyme", "Stafford"]);
        assert_eq!(districts("West Yorkshire"), ["Leeds"]);
        // The region comes first, and the authority can be asked for.
        assert_eq!(districts("West Midlands").len(), 3);
        assert_eq!(districts("West Midlands (combined authority)"), ["Dudley"]);
        assert!(find("Newcastle").unwrap_err().to_string().contains("Newcastle upon Tyne or Newcastle-under-Lyme"));
        assert!(find("Atlantis").is_err());
        assert_eq!(separate(&["Wales".into(), "UK".into()]), ["Wales", "England", "Scotland", "Northern Ireland"]);
    }

    #[test]
    fn sizes_are_known_from_codes() {
        let level = |codes: &[&str]| level_of(&codes.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>()).map(Level::title);
        assert_eq!(level(&["E01011264", "W01000001"]), Some(Level::Lsoa.title()));
        assert_eq!(level(&["E06000001", "E07000008"]), Some(Level::Districts.title()));
        assert_eq!(level(&["E06000001", "E10000003"]), Some(Level::Counties.title()));
        assert_eq!(level(&["E01011264", "E02000001"]), None);
        assert_eq!(level(&["1", "2"]), None);
        assert_eq!(level(&[]), None);
    }

    #[test]
    fn old_codes_of_districts_are_renewed() {
        let codes = |c: &[&str]| c.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>();
        assert!(are_old(&codes(&["00DA", "60QA", "95ZZ"])));
        assert!(!are_old(&codes(&["E08000035"])) && !are_old(&codes(&["1234", "Leeds"])) && !are_old(&[]));
        let new = BTreeMap::from([("00DA".to_owned(), "E08000035".to_owned()), ("00QA".to_owned(), "S12000033".to_owned())]);
        assert_eq!(["00DA", "60QA", "95ZZ"].map(|c| renew(c, &new)), ["E08000035", "S12000033", "95ZZ"]);
        assert_eq!((other_code("E08000020"), other_code("E08000037"), other_code("E08000035")), (Some("E08000037"), Some("E08000020"), None));
    }

    #[test]
    fn editions_are_read_from_names_of_services() {
        let when = |name: &str| edition(Level::Districts, name).map(|e| (e.when, e.code));
        assert_eq!(when("Local_Authority_Districts_December_2023_Boundaries_UK_BGC"), Some(("December 2023".into(), "LAD23CD".into())));
        assert_eq!(when("Local_Authority_Districts_(DEC_2025)_Boundaries_UK_BGC"), Some(("December 2025".into(), "LAD25CD".into())));
        assert_eq!(when("Local_Authority_Districts_December_2023_Boundaries_UK_BFC"), None);
        assert_eq!(when("Local_Authority_Districts_May_2024_Boundaries_UK_BGC"), None);
        assert_eq!(quoted(["King's Lynn"]), "'King''s Lynn'");
    }
}
