//! Variables from Nomis, the statistics service of the ONS.

use super::{ons::{self, Level}, web};
use crate::{Answer, Workshop, files::clip, input};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex, OnceLock}};
use zds_core::{Control, Error};

const SERVICE: &str = "https://www.nomisweb.co.uk/api/v01/dataset";
/// Rows in one answer for people without an account.
const PAGE: usize = 25_000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FindVariables {
    /// One to three plain words, such as "unemployment" or "house tenure".
    words: String,
}

/// Everything that Nomis has, asked for once.
fn all_datasets(control: &Control) -> Result<&'static [Value], Error> {
    static LIST: OnceLock<Value> = OnceLock::new();
    if LIST.get().is_none() {
        let _ = LIST.set(web::json(&web::get(&format!("{SERVICE}/def.sdmx.json"), &[], control)?)?);
    }
    Ok(list(&LIST.get().expect("just set")["structure"]["keyfamilies"]["keyfamily"]))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShowCensus {
    /// Size of the areas, to leave out what does not exist for them. That of the open project, if there is one.
    areas: Option<Level>,
}

/// The tables of the Census 2021 with one topic each, by name.
pub(crate) fn show_census(_: &Workshop, a: ShowCensus, control: &Control) -> Answer {
    let tables = census_tables(all_datasets(control)?, a.areas);
    if tables.is_empty() {
        return input("the list of census tables cannot be had now; try find_variables");
    }
    Ok(json!({ "tables": tables, "note": "The person now sees this list, with the categories of each table, and can tick what they want. Do not repeat it. Write one short sentence and wait." }))
}

fn census_tables(datasets: &[Value], areas: Option<Level>) -> Vec<Value> {
    let level = areas.map(|a| match a {
        Level::OutputAreas => "oa2021",
        Level::Lsoa => "lsoa2021",
        Level::Msoa => "msoa2021",
        Level::Districts | Level::Counties => "la2021",
    });
    let mut tables: Vec<(String, Value)> = datasets.iter().filter(|d| note(d, "contenttype/sources") == "census_2021_ts").filter_map(|d| {
        // Tables for national parks say nothing about sizes.
        let mut sizes = note(d, "contenttype/geoglevel").split(',').filter(|s| !s.is_empty()).peekable();
        sizes.peek()?;
        if level.is_some_and(|l| !sizes.any(|s| s == l)) {
            return None;
        }
        let (code, name) = d["name"]["value"].as_str()?.split_once(" - ")?;
        let name = name.trim();
        Some((name.to_lowercase(), json!({ "dataset": d["id"], "name": name, "code": code.trim(), "counts": note(d, "Units").to_lowercase() })))
    }).collect();
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    tables.into_iter().map(|t| t.1).collect()
}

/// What can be chosen from a dataset, for a person to tick.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Categories {
    pub dimension: String,
    pub about: String,
    pub names: Vec<String>,
}

/// Categories of a dataset. Those with one choice only are left out.
/// It waits for the service, so it must not be called from asynchronous code.
pub fn categories(dataset: &str) -> Result<Vec<Categories>, String> {
    let found = self::dataset(dataset, &Control::default()).map_err(|e| e.to_string())?;
    Ok(found.dimensions.iter().filter(|d| d.concept != "measures" && d.codes.len() > 1)
        .map(|d| Categories { dimension: d.concept.clone(), about: d.name.clone(), names: d.codes.iter().map(|c| c.1.clone()).collect() }).collect())
}

pub(crate) fn find_variables(_: &Workshop, a: FindVariables, control: &Control) -> Answer {
    let datasets = all_datasets(control)?;
    let words: Vec<String> = a.words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(stem).collect();
    if words.is_empty() {
        return input("give at least one word to look for");
    }
    let mut found: Vec<(i32, &Value)> = datasets.iter().filter_map(|d| Some((score(d, &words)?, d))).collect();
    found.sort_by_key(|f| -f.0);
    let shown: Vec<Value> = found.iter().take(12).map(|(_, d)| {
        json!({ "dataset": d["id"], "name": clip(d["name"]["value"].as_str().unwrap_or_default()), "counts": note(d, "Units"), "updated": note(d, "LastUpdated").get(..10) })
    }).collect();
    Ok(json!({ "found": found.len(), "best": shown, "next": if shown.is_empty() { "try another word" } else { "call describe_variables with the dataset that fits" } }))
}

/// "claimants" and "claimant" are the same word here.
fn stem(word: &str) -> String {
    word.strip_suffix('s').filter(|w| w.len() > 3).unwrap_or(word).to_owned()
}

fn note<'a>(dataset: &'a Value, title: &str) -> &'a str {
    dataset["annotations"]["annotation"].as_array().into_iter().flatten().find(|a| a["annotationtitle"] == title).and_then(|a| a["annotationtext"].as_str()).unwrap_or_default()
}

/// How well a dataset fits the words. Newer and simpler ones come first.
fn score(dataset: &Value, words: &[String]) -> Option<i32> {
    let name = dataset["name"]["value"].as_str()?.to_lowercase();
    let more = format!("{} {}", note(dataset, "Keywords"), note(dataset, "SubDescription")).to_lowercase();
    let hits: i32 = words.iter().map(|w| if name.contains(w.as_str()) { 6 } else if more.contains(w.as_str()) { 3 } else { 0 }).sum();
    if hits == 0 {
        return None;
    }
    let kind = match note(dataset, "contenttype/sources") {
        "census_2021_ts" => 4,
        "pest" | "cc" => 4,
        "census_2021_rm" | "aps" | "bres" => 1,
        old if ["census_2011", "census_2001", "census_19"].iter().any(|c| old.starts_with(c)) => -5,
        _ => 0,
    };
    let current = if note(dataset, "Status").starts_with("Current") { 0 } else { -3 };
    Some(hits + kind + current - (name.len() / 60) as i32)
}

/// What a dataset offers.
pub(crate) struct Dataset {
    pub id: String,
    pub name: String,
    coverage: String,
    /// Sizes of areas: code and name.
    types: Vec<(String, String)>,
    times: Vec<(String, String)>,
    dimensions: Vec<Dimension>,
}

struct Dimension {
    concept: String,
    name: String,
    codes: Vec<(String, String)>,
    /// Used when nothing is chosen.
    usual: Option<String>,
}

/// Lists of one entry are given as the entry itself.
fn list(value: &Value) -> &[Value] {
    match value {
        Value::Array(list) => list,
        Value::Null => &[],
        one => std::slice::from_ref(one),
    }
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

pub(crate) fn dataset(id: &str, control: &Control) -> Result<Arc<Dataset>, Error> {
    static KNOWN: OnceLock<Mutex<HashMap<String, Arc<Dataset>>>> = OnceLock::new();
    let known = || KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let id = id.trim().to_uppercase();
    let good = id.strip_prefix("NM_").is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '_'));
    if !good {
        return input("a dataset has a number such as NM_2055_1; look for it with find_variables");
    }
    if let Some(found) = known().get(&id) {
        return Ok(found.clone());
    }
    let answer = web::json(&web::get(&format!("{SERVICE}/{id}.overview.json"), &[], control)?)?;
    let found = Arc::new(read_dataset(&id, &answer["overview"])?);
    known().insert(id, found.clone());
    Ok(found)
}

fn read_dataset(id: &str, overview: &Value) -> Result<Dataset, Error> {
    let mut found = Dataset {
        id: id.into(), name: overview["name"].as_str().unwrap_or_default().into(), coverage: overview["coverage"].as_str().unwrap_or_default().into(),
        types: vec![], times: vec![], dimensions: vec![],
    };
    for d in list(&overview["dimensions"]["dimension"]) {
        let codes: Vec<(String, String)> = list(&d["codes"]["code"]).iter().map(|c| (plain(&c["value"]), plain(&c["name"]))).collect();
        match d["concept"].as_str().unwrap_or_default() {
            "geography" => found.types = list(&d["types"]["type"]).iter().map(|t| (plain(&t["value"]), plain(&t["name"]).to_lowercase())).collect(),
            "time" => found.times = codes,
            concept => {
                let usual = list(&d["defaults"]["code"]).first().map(|c| plain(&c["value"])).or_else(|| (codes.len() == 1).then(|| codes[0].0.clone()));
                found.dimensions.push(Dimension { concept: concept.into(), name: plain(&d["name"]), codes, usual });
            }
        }
    }
    if found.name.is_empty() || found.types.is_empty() { input(format!("Nomis has no dataset {id} about areas")) } else { Ok(found) }
}

/// Year of the boundaries, from the name of a size of areas.
fn year(name: &str) -> i32 {
    let last = name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok().filter(|y| (1990..2100).contains(y))).next_back().unwrap_or(0);
    if name.contains("prior to") { last - 1 } else { last }
}

impl Dataset {
    /// First letters of the codes of areas that it covers.
    pub(crate) fn countries(&self) -> &'static [char] {
        match self.coverage.as_str() {
            "England and Wales" => &['E', 'W'],
            "England" => &['E'],
            "Wales" => &['W'],
            "Scotland" => &['S'],
            "Northern Ireland" => &['N'],
            "Great Britain" => &['E', 'W', 'S'],
            _ => &['E', 'W', 'S', 'N'],
        }
    }

    /// Nomis's code for a size of areas, and the year of its boundaries.
    pub(crate) fn geography(&self, level: Level) -> Option<(&str, i32)> {
        let wanted: &[&str] = match level {
            Level::OutputAreas => &["2021 output areas"],
            Level::Lsoa => &["2021 super output areas - lower layer"],
            Level::Msoa => &["2021 super output areas - middle layer"],
            Level::Districts => &["local authorities: district"],
            Level::Counties => &["local authorities: county / unitary"],
        };
        self.types.iter().filter(|(_, name)| wanted.iter().any(|w| name.contains(w))).map(|(code, name)| (code.as_str(), year(name))).max_by_key(|t| t.1)
    }

    /// Nomis's code for the edition of a size of areas that has these codes,
    /// and how many of them it lacks.
    pub(crate) fn geography_of(&self, level: Level, codes: &[String], control: &Control) -> Result<(&str, usize), Error> {
        let none = || input(format!("{} ({}) has no data for the areas of this project; it has {}", self.id, self.name, self.levels().join(", ")));
        if let Some(new) = ons::are_of_2021(level, codes, control)? {
            let small = match level {
                Level::OutputAreas => "output areas",
                Level::Lsoa => "super output areas - lower layer",
                _ => "super output areas - middle layer",
            };
            let year = if new { "2021" } else { "2011" };
            return match self.types.iter().find(|t| t.1.contains(&format!("{year} {small}"))) {
                Some(found) => Ok((&found.0, 0)),
                None if !new => input(format!("the areas of this project are not those of 2021, and {} has no data for older ones", self.id)),
                None => none(),
            };
        }
        let word = if level == Level::Counties { "local authorities: county / unitary" } else { "local authorities: district" };
        let mut editions: Vec<(&str, i32)> = self.types.iter().filter(|t| t.1.contains(word)).map(|t| (t.0.as_str(), year(&t.1))).collect();
        editions.sort_by_key(|e| -e.1);
        let mut best: Option<(usize, &str)> = None;
        for (geography, _) in editions.into_iter().take(6) {
            let known = self::codes(self, geography, control)?;
            let missing = codes.iter().filter(|c| !known.contains(*c) && !ons::other_code(c).is_some_and(|o| known.contains(o))).count();
            if best.is_none_or(|b| missing < b.0) {
                best = Some((missing, geography));
            }
            if missing == 0 {
                break;
            }
        }
        match best {
            Some((missing, geography)) if missing * 2 < codes.len() => Ok((geography, missing)),
            _ => none(),
        }
    }

    fn levels(&self) -> Vec<&'static str> {
        [(Level::OutputAreas, "output_areas"), (Level::Lsoa, "lsoa"), (Level::Msoa, "msoa"), (Level::Districts, "districts"), (Level::Counties, "counties")]
            .into_iter().filter(|(level, _)| self.geography(*level).is_some()).map(|l| l.1).collect()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DescribeVariables {
    /// Number of the dataset, such as NM_2055_1.
    dataset: String,
    /// Show only categories that have this text in them, for long lists such as ages.
    find: Option<String>,
}

pub(crate) fn describe_variables(_: &Workshop, a: DescribeVariables, control: &Control) -> Answer {
    let d = dataset(&a.dataset, control)?;
    let find = a.find.map(|f| f.trim().to_lowercase()).filter(|f| !f.is_empty());
    let dimensions: Vec<Value> = d.dimensions.iter().map(|x| {
        let fits: Vec<&(String, String)> = x.codes.iter().filter(|c| find.as_ref().is_none_or(|f| c.1.to_lowercase().contains(f)) || x.codes.len() <= 30).collect();
        let shown: Vec<String> = fits.iter().take(30).map(|c| format!("{}: {}", c.0, clip(&c.1))).collect();
        let usual = x.usual.as_ref().and_then(|u| x.codes.iter().find(|c| c.0 == *u)).map(|c| clip(&c.1));
        json!({ "dimension": x.concept, "about": clip(&x.name), "categories": shown, "not_shown": fits.len() - shown.len(), "if_not_chosen": usual })
    }).collect();
    let times: Vec<&str> = d.times.iter().rev().take(12).map(|t| t.0.as_str()).collect();
    let mut found = json!({
        "dataset": d.id, "name": clip(&d.name), "covers": d.coverage, "sizes_of_areas": d.levels(),
        "dimensions": dimensions,
        "how_to_offer": json!({ "name": "SHORT_NAME", "categories": [example(&d).unwrap_or("total")], "dataset": d.id }),
    });
    // With one year there is nothing to choose, and models that write it forget the categories.
    if d.times.len() > 1 {
        found["newest_times"] = json!(times);
        found["oldest_time"] = json!(d.times[0].0);
    }
    Ok(found)
}

/// Some models write codes as numbers.
#[derive(Clone, Deserialize)]
#[serde(from = "Value")]
pub(crate) struct Text(String);

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<Value> for Text {
    fn from(value: Value) -> Self {
        Self(plain(&value))
    }
}

/// One column of numbers, fully chosen.
pub(crate) struct Column {
    pub dataset: Arc<Dataset>,
    pub time: String,
    /// What it holds, in words.
    pub about: String,
    query: Vec<(String, String)>,
    /// It counts everything there is, and not only some categories.
    pub everyone: bool,
}

pub(crate) fn column(name: &str, id: &str, categories: &[Text], time: Option<&str>, level: Level, control: &Control) -> Result<Column, Error> {
    choose(name, dataset(id, control)?, categories, time, level)
}

/// Tells whether a category, with its code and name, is the one that is meant.
type Way<'a> = &'a dyn Fn(&(String, String)) -> bool;

/// Finds the dimension and the code that a category stands for. It can be
/// written as a name, a code, both ("4: Bad health"), or after its dimension.
fn category<'a>(d: &'a Dataset, asked: &str) -> Result<(&'a Dimension, &'a str), Error> {
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let mut dimensions: Vec<&Dimension> = d.dimensions.iter().filter(|x| x.concept != "measures").collect();
    let mut rest = asked.trim();
    if let Some((first, more)) = rest.split_once([':', '='])
        && let Some(own) = d.dimensions.iter().find(|x| same(&x.concept, first))
    {
        (dimensions, rest) = (vec![own], more.trim());
    }
    let (code, name) = rest.split_once(':').map_or((rest, ""), |(code, name)| (code, name.trim().trim_end_matches('…')));
    let begins = |whole: &str| whole.to_lowercase().starts_with(&name.to_lowercase());
    // The surest way of reading it comes first. With a number and a name that
    // do not belong together, the name counts: models mix up numbers.
    let ways: [Way; 4] = [&|c| same(&c.1, rest), &|c| same(&c.0, code) && begins(&c.1), &|c| same(&c.1, name), &|c| same(&c.0, rest)];
    for way in ways {
        let found: Vec<(&Dimension, &str)> = dimensions.iter().filter_map(|x| Some((*x, x.codes.iter().find(|c| way(c))?.0.as_str()))).collect();
        match found[..] {
            [] => {}
            [one] => return Ok(one),
            _ => return input(format!("{asked} is in several dimensions; write which, such as \"{}: {asked}\"", found[0].0.concept)),
        }
    }
    input(format!("{} has no category {asked}. {}", d.id, there_are(d)))
}

/// The categories of a dataset, as far as they are few.
fn there_are(d: &Dataset) -> String {
    let list: Vec<String> = d.dimensions.iter().filter(|x| x.concept != "measures" && x.codes.len() > 1).map(|x| {
        let shown: Vec<String> = x.codes.iter().take(12).map(|c| format!("{}: {}", c.0, clip(&c.1))).collect();
        format!("{} [{}{}]", x.concept, shown.join("; "), if x.codes.len() > 12 { "; and more, see describe_variables" } else { "" })
    }).collect();
    format!("There are: {}", list.join(", "))
}

/// A category to show how it is written: not the usual one, which is a total.
fn example(d: &Dataset) -> Option<&str> {
    let x = d.dimensions.iter().find(|x| x.concept != "measures" && x.codes.len() > 1)?;
    x.codes.iter().rev().find(|c| Some(&c.0) != x.usual.as_ref()).map(|c| c.1.as_str())
}

/// Categories that the name of a field may stand for, such as BAD_HEALTH.
fn guess<'a>(d: &'a Dataset, name: &str) -> Vec<&'a str> {
    let split = |text: &str| -> Vec<String> { text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_owned).collect() };
    let wanted = split(name);
    let hits = |category: &str| {
        let words = split(category);
        wanted.iter().filter(|w| words.iter().any(|x| x.starts_with(w.as_str()) || w.starts_with(x.as_str()))).count()
    };
    let all: Vec<(usize, &str)> = d.dimensions.iter().filter(|x| x.concept != "measures").flat_map(|x| x.codes.iter().filter(|c| Some(&c.0) != x.usual.as_ref())).map(|c| (hits(&c.1), c.1.as_str())).collect();
    let most = all.iter().map(|a| a.0).max().unwrap_or(0);
    all.into_iter().filter(|a| most > 0 && a.0 == most).map(|a| a.1).take(3).collect()
}

fn choose(name: &str, d: Arc<Dataset>, categories: &[Text], time: Option<&str>, level: Level) -> Result<Column, Error> {
    let Some((geography, _)) = d.geography(level) else {
        return input(format!("{} ({}) has no data for these areas; it has {}", d.id, d.name, d.levels().join(", ")));
    };
    let time = match time.map(str::trim).filter(|t| !t.is_empty() && *t != "latest") {
        None => d.times.last().map(|t| t.0.clone()).unwrap_or_else(|| "latest".into()),
        Some(asked) => match d.times.iter().rev().find(|t| t.0 == asked || t.0.starts_with(&format!("{asked}-")) || t.1.eq_ignore_ascii_case(asked)) {
            Some(found) => found.0.clone(),
            None => return input(format!("{} has no data for {asked}; the newest are {}", d.id, d.times.iter().rev().take(5).map(|t| t.0.as_str()).collect::<Vec<_>>().join(", "))),
        },
    };
    // Otherwise a field such as BAD_HEALTH would silently hold everyone.
    if categories.is_empty() && let Some(example) = example(&d) {
        let guessed = Some(guess(&d, name)).filter(|g| !g.is_empty()).unwrap_or_else(|| vec![example]);
        return input(format!("nothing was downloaded: {name} has no categories, so it is not clear what to count. Write it like this, with the categories that are meant: {{\"name\": \"{name}\", \"categories\": {}, \"dataset\": \"{}\"}}. For everyone the categories are [\"total\"]. {}", json!(guessed), d.id, there_are(&d)));
    }
    let mut chosen: Vec<(&str, Vec<String>)> = Vec::new();
    for Text(asked) in categories.iter().filter(|c| !["total", "all", "everyone"].contains(&c.0.trim().to_lowercase().as_str())) {
        let (x, code) = category(&d, asked)?;
        match chosen.iter_mut().find(|c| c.0 == x.concept) {
            Some((_, codes)) if codes.iter().any(|c| c == code) => {}
            Some((_, codes)) => codes.push(code.into()),
            None => chosen.push((&x.concept, vec![code.into()])),
        }
    }
    let mut query = vec![("geography".to_owned(), geography.to_owned()), ("time".to_owned(), time.clone())];
    let mut about = Vec::new();
    let mut everyone = true;
    for x in &d.dimensions {
        let name = |code: &str| x.codes.iter().find(|c| c.0 == code).map_or_else(|| code.to_owned(), |c| c.1.clone());
        let codes = chosen.iter().find(|c| c.0 == x.concept).map(|c| c.1.clone()).unwrap_or_default();
        everyone &= codes.is_empty() || x.usual.as_ref().is_some_and(|u| codes == [u.clone()]);
        let codes = match (codes.is_empty(), &x.usual) {
            (false, _) => codes,
            (true, Some(usual)) => vec![usual.clone()],
            (true, None) => return input(format!("choose a category of {} ({}) too, written like \"{}: {}\"", x.concept, x.name, x.concept, x.codes.first().map_or("", |c| &c.1))),
        };
        if x.concept != "measures" || codes[0] != "20100" {
            about.push(codes.iter().map(|c| name(c)).collect::<Vec<_>>().join(" + "));
        }
        query.push((x.concept.clone(), codes.join(",")));
    }
    drop(chosen);
    Ok(Column { about: about.join(", "), dataset: d, time, query, everyone })
}

impl Column {
    /// For the areas of another edition.
    pub(crate) fn at(mut self, geography: &str) -> Self {
        self.query[0].1 = geography.to_owned();
        self
    }

    /// Whether both are the same numbers.
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.dataset.id == other.dataset.id && self.query == other.query
    }

    /// The address of the data, to keep with them.
    pub(crate) fn address(&self) -> String {
        format!("{SERVICE}/{}.data.csv?{}", self.dataset.id, self.query.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"))
    }

    /// Downloads the numbers, by code of the area. With `only`, asks for these
    /// areas, which is much faster than all when they are few.
    pub(crate) fn values(&self, only: Option<&[String]>, control: &Control) -> Result<HashMap<String, f64>, Error> {
        let mut all = HashMap::new();
        match only {
            Some(codes) => codes.chunks(400).try_for_each(|part| self.pages(Some(&part.join(",")), &mut all, control))?,
            None => self.pages(None, &mut all, control)?,
        }
        if all.is_empty() { input(format!("Nomis gave no numbers for {} ({})", self.dataset.name, self.about)) } else { Ok(all) }
    }

    fn pages(&self, places: Option<&str>, all: &mut HashMap<String, f64>, control: &Control) -> Result<(), Error> {
        let mut from = 0;
        loop {
            let (offset, limit) = (from.to_string(), PAGE.to_string());
            let mut query: Vec<(&str, &str)> = self.query.iter().map(|(k, v)| (k.as_str(), if k == "geography" { places.unwrap_or(v) } else { v })).collect();
            query.extend([("select", "geography_code,obs_value"), ("recordoffset", &offset), ("recordlimit", &limit)]);
            let bytes = web::get(&format!("{SERVICE}/{}.data.csv", self.dataset.id), &query, control)?;
            let rows = add_rows(&bytes, all)?;
            if rows < PAGE {
                return Ok(());
            }
            from += rows;
        }
    }
}

fn add_rows(bytes: &[u8], all: &mut HashMap<String, f64>) -> Result<usize, Error> {
    let mut rows = 0;
    for row in csv::Reader::from_reader(bytes).records() {
        let Ok(row) = row else { return input("Nomis gave a table that cannot be read; try again later") };
        rows += 1;
        // Numbers that are held back are left empty.
        if let (Some(code), Some(Ok(value))) = (row.get(0), row.get(1).map(str::parse::<f64>)) {
            *all.entry(code.to_owned()).or_default() += value;
        }
    }
    Ok(rows)
}

/// Codes of all areas of one size, which cost nothing to ask for.
pub(crate) fn codes(d: &Dataset, geography: &str, control: &Control) -> Result<HashSet<String>, Error> {
    let answer = web::json(&web::get(&format!("{SERVICE}/{}/geography/{geography}.def.sdmx.json", d.id), &[], control)?)?;
    let found = list(&answer["structure"]["codelists"]["codelist"]).iter().flat_map(|l| list(&l["code"]))
        .filter_map(|c| list(&c["annotations"]["annotation"]).iter().find(|a| a["annotationtitle"] == "GeogCode").map(|a| plain(&a["annotationtext"])));
    Ok(found.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health() -> Arc<Dataset> {
        let overview = json!({ "name": "TS037 - General health", "coverage": "England and Wales", "dimensions": { "dimension": [
            { "concept": "time", "codes": { "code": { "name": 2021, "value": 2021 } } },
            { "concept": "geography", "types": { "type": [
                { "name": "2021 super output areas - lower layer", "value": "TYPE151" },
                { "name": "local authorities: district / unitary (as of April 2023)", "value": "TYPE424" },
                { "name": "local authorities: district / unitary (prior to April 2015)", "value": "TYPE464" } ] } },
            { "concept": "health", "name": "General health", "defaults": { "code": { "value": 0 } },
              "codes": { "code": [{ "name": "Total", "value": 0 }, { "name": "Bad health", "value": 4 }, { "name": "Very bad health", "value": 5 }] } },
            { "concept": "measures", "name": "measures", "defaults": { "code": [{ "value": 20100 }] }, "codes": { "code": [{ "name": "value", "value": 20100 }, { "name": "percent", "value": 20301 }] } },
        ] } });
        Arc::new(read_dataset("NM_1_1", &overview).unwrap())
    }

    fn pick(categories: &[&str]) -> Vec<Text> {
        categories.iter().map(|c| Text((*c).into())).collect()
    }

    #[test]
    fn categories_are_chosen_by_code_or_name() {
        for asked in [["4", "5"], ["bad health", "Very bad health"], ["4: Bad health", "5: Very bad health"], ["health: Bad health", "health=5"], ["health: 4: Bad health", "5"]] {
            let column = choose("X", health(), &pick(&asked), None, Level::Lsoa).unwrap();
            assert_eq!(column.about, "Bad health + Very bad health");
            assert!(!column.everyone);
            assert!(column.address().ends_with("NM_1_1.data.csv?geography=TYPE151&time=2021&health=4,5&measures=20100"), "{}", column.address());
        }
        for total in ["0", "Total", "total", "everyone"] {
            let column = choose("X", health(), &pick(&[total]), Some("2021"), Level::Districts).unwrap();
            assert!(column.about == "Total" && column.everyone);
        }
        // Nothing chosen is a mistake, and not everyone.
        let told = choose("BAD_HEALTH", health(), &[], None, Level::Lsoa).err().unwrap().to_string();
        assert!(told.contains("health [0: Total; 4: Bad health; 5: Very bad health]") && told.contains(r#""categories": ["Bad health","Very bad health"]"#), "{told}");
        assert_eq!(health().geography(Level::Districts), Some(("TYPE424", 2023)));
        let problem = |categories: &[&str], time, level| choose("X", health(), &pick(categories), time, level).err().unwrap().to_string();
        assert!(problem(&["9"], None, Level::Lsoa).contains("no category 9"));
        // A wrong number beside a name must not bring other data.
        assert_eq!(choose("X", health(), &pick(&["5: Bad health"]), None, Level::Lsoa).unwrap().about, "Bad health");
        assert_eq!(choose("X", health(), &pick(&["5: Very bad…"]), None, Level::Lsoa).unwrap().about, "Very bad health");
        assert!(problem(&["5: Good health"], None, Level::Lsoa).contains("no category 5: Good health"));
        assert!(problem(&[], Some("1999"), Level::Lsoa).contains("no data for 1999"));
        assert!(problem(&[], None, Level::Msoa).contains("it has lsoa, districts"));
    }

    #[test]
    fn a_code_in_two_dimensions_is_not_guessed() {
        let code = |name: &str, value: i32| json!({ "name": name, "value": value });
        let overview = json!({ "name": "Population", "coverage": "United Kingdom", "dimensions": { "dimension": [
            { "concept": "time", "codes": { "code": code("2024", 2024) } },
            { "concept": "geography", "types": { "type": { "name": "local authorities: district / unitary (as of April 2023)", "value": "TYPE424" } } },
            { "concept": "gender", "name": "Sex", "defaults": { "code": { "value": 0 } }, "codes": { "code": [code("Total", 0), code("Male", 1), code("Female", 2)] } },
            { "concept": "c_age", "name": "Age", "defaults": { "code": { "value": 200 } }, "codes": { "code": [code("All Ages", 200), code("Age 0", 0), code("Age 1", 1)] } },
        ] } });
        let d = Arc::new(read_dataset("NM_2_1", &overview).unwrap());
        let pick = |categories: &[&str]| choose("X", d.clone(), &pick(categories), None, Level::Districts);
        assert!(pick(&["1"]).err().unwrap().to_string().contains(r#""gender: 1""#));
        assert_eq!(pick(&["c_age: 1", "Female"]).unwrap().about, "Female, Age 1");
        assert_eq!(pick(&["0: Age 0"]).unwrap().about, "Total, Age 0");
        assert_eq!(pick(&["total"]).unwrap().about, "Total, All Ages");
    }

    #[test]
    fn census_tables_fit_the_size_of_areas() {
        let table = |id: &str, name: &str, source: &str, sizes: &str| {
            let note = |title: &str, text: &str| json!({ "annotationtitle": title, "annotationtext": text });
            json!({ "id": id, "name": { "value": name }, "annotations": { "annotation": [note("contenttype/sources", source), note("contenttype/geoglevel", sizes), note("Units", "Persons")] } })
        };
        let all = [
            table("A", "TS030 - Religion", "census_2021_ts", "oa2021,lsoa2021,la2021"), table("B", "TS021 - Ethnic group", "census_2021_ts", "msoa2021,la2021"),
            table("C", "TS060NP - Industry - National Parks", "census_2021_ts", ""), table("D", "Claimants", "cc", "lsoa2021"),
        ];
        let ids = |areas| census_tables(&all, areas).iter().map(|t| t["dataset"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(None), ["B", "A"]);
        assert_eq!(ids(Some(Level::Lsoa)), ["A"]);
    }

    #[test]
    fn rows_of_an_area_are_added_up() {
        let mut all = HashMap::new();
        assert_eq!(add_rows(b"\"GEOGRAPHY_CODE\",\"OBS_VALUE\"\n\"E01\",5\n\"E01\",2\n\"E02\",\n", &mut all).unwrap(), 3);
        assert_eq!(all, HashMap::from([("E01".to_owned(), 7.0)]));
    }
}
