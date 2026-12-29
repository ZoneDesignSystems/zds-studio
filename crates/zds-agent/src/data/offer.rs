//! What an agent wants to download is first shown to the person. Only what
//! they accept is fetched, exactly as shown.

use super::{nomis::{self, Column, Text}, ons::{self, Areas, Level}, web};
use crate::{Answer, Workshop, input, plain_name, projects, tidy};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::{HashMap, HashSet}, path::Path, sync::{Mutex, atomic::{AtomicU64, Ordering}}};
#[cfg(not(target_family = "wasm"))]
use std::{sync::mpsc::{RecvTimeoutError, Sender, channel}, time::Duration};
use zds_core::{table::Value as Cell, Control, Error, Fields, Layer, Project, ReadOptions, flows::FlowOptions};

const LICENCE: &str = "Open Government Licence v3.0";
const MOVES: &str = "https://www.ons.gov.uk/file?uri=/peoplepopulationandcommunity/populationandmigration/populationestimates/datasets/internalmigrationinenglandandwales/movesbylocalauthoritiesandregionsbyageandsexincludingoriginanddestinationmovesyearendingjune20252023localauthorityboundaries/internalmigration2025tables.xlsx";
const MOVES_SHEET: &str = "IM2025-T2";
const DECLINED: &str = "the person declined; ask what they would like instead, and do not offer the same again";
/// Larger maps are slow to design with.
const MOST_AREAS: usize = if cfg!(target_family = "wasm") { crate::WEB_MOST_AREAS } else { 40_000 };
/// Where the file of moves is read. Its website does not let other web pages
/// read it, so the web version has a copy beside the page.
const MOVES_FILE: &str = if cfg!(target_family = "wasm") { "page:ONS_moves_2025.xlsx" } else { MOVES };
const COPIED: &str = "The ONS website does not let other web pages read this file, so this website holds a copy of it, made on 29 December 2026. It is the same file.";

/// Where the person sits: offers are shown there, and answered.
pub struct Desk {
    last: AtomicU64,
    #[cfg(not(target_family = "wasm"))]
    open: Mutex<HashMap<u64, Sender<Vec<usize>>>>,
    #[cfg(target_family = "wasm")]
    asked: Mutex<Asked>,
    show: Box<dyn Fn(Offer) + Send + Sync>,
}

/// What is offered now, and what the person decided about it. A tool cannot
/// wait in a browser, so it is run again, and must offer the very same.
#[cfg(target_family = "wasm")]
#[derive(Default)]
struct Asked {
    waiting: Option<(u64, String)>,
    decided: Option<(String, Vec<usize>)>,
}

/// Files that an agent would like to download.
#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    pub number: u64,
    pub project: String,
    /// The project is there already, and gets more fields.
    pub adds: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub source: &'static str,
    pub licence: &'static str,
    pub address: String,
    /// Why it does not come straight from the source, if so.
    pub copied: Option<&'static str>,
    /// Nothing can be done without it.
    pub needed: bool,
}

impl Desk {
    pub fn new(show: impl Fn(Offer) + Send + Sync + 'static) -> Self {
        Self {
            last: AtomicU64::new(0),
            #[cfg(not(target_family = "wasm"))]
            open: Default::default(),
            #[cfg(target_family = "wasm")]
            asked: Default::default(),
            show: Box::new(show),
        }
    }
}

#[cfg(target_family = "wasm")]
impl Desk {
    fn asked(&self) -> std::sync::MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The person's decision: the items to download, or none.
    pub fn decide(&self, number: u64, accepted: Vec<usize>) -> bool {
        let mut asked = self.asked();
        let Some((_, what)) = asked.waiting.take_if(|(n, _)| *n == number) else { return false };
        asked.decided = Some((what, accepted));
        true
    }

    /// Whether the last tool ended only because the person has to decide first.
    pub(crate) fn is_waiting(&self) -> bool {
        self.asked().waiting.is_some()
    }

    pub(crate) fn withdraw(&self) {
        *self.asked() = Asked::default();
    }

    fn ask(&self, project: &str, adds: bool, items: &[Item], _: &Control) -> Result<Vec<usize>, Error> {
        let what = json!([project, adds, items]).to_string();
        if let Some((same, accepted)) = self.asked().decided.take()
            && same == what
        {
            return Ok(accepted);
        }
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.asked().waiting = Some((number, what));
        (self.show)(Offer { number, project: project.into(), adds, items: items.to_vec() });
        input("the person has not decided yet")
    }
}

#[cfg(not(target_family = "wasm"))]
impl Desk {
    /// Here a tool waits itself.
    pub(crate) fn is_waiting(&self) -> bool {
        false
    }

    pub(crate) fn withdraw(&self) {}

    fn open(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Sender<Vec<usize>>>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The person's decision: the items to download, or none.
    pub fn decide(&self, number: u64, accepted: Vec<usize>) -> bool {
        self.open().remove(&number).is_some_and(|waiting| waiting.send(accepted).is_ok())
    }

    /// Shows an offer and waits. An offer can be accepted only once.
    fn ask(&self, project: &str, adds: bool, items: &[Item], control: &Control) -> Result<Vec<usize>, Error> {
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let (send, receive) = channel();
        self.open().insert(number, send);
        (self.show)(Offer { number, project: project.into(), adds, items: items.to_vec() });
        loop {
            match receive.recv_timeout(Duration::from_millis(100)) {
                Ok(accepted) => return Ok(accepted),
                Err(RecvTimeoutError::Timeout) if !control.is_cancelled() => {}
                Err(_) => {
                    self.open().remove(&number);
                    return input("cancelled");
                }
            }
        }
    }
}

/// One variable to get.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Wanted {
    // Models write in this order. With the categories between the dataset and the year, they often left them out.
    /// Short name for the field in the project, with letters, digits and _, such as POP or BAD_HEALTH.
    name: String,
    /// What to count: one or more categories as listed by describe_variables, such as ["Bad health", "Very bad health"]. Several are added up. ["total"] for everyone.
    #[serde(default)]
    #[schemars(required, with = "Vec<String>")]
    categories: Vec<Text>,
    /// Number of the Nomis dataset.
    dataset: String,
    /// Only if the person wants a certain year or month. The newest, if left out.
    time: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OfferData {
    /// Name for the new project, such as "Leeds health".
    project: String,
    /// Size of the areas that zones will be made of.
    areas: Level,
    /// The part of the UK that the question is about: names of countries, regions, counties, combined authorities or districts, such as ["Wales"], ["Leeds"] or ["England", "Scotland"]. ["United Kingdom"] for all of it.
    places: Vec<String>,
    /// The variables. For shares and rates, also add the total from the same dataset and year, which is its usual category.
    variables: Vec<Wanted>,
    /// Also get moves of people between districts, for the year to June 2025. Only for districts of England and Wales, and only when the question is about moves.
    #[serde(default)]
    moves: bool,
}

/// Categories of one dataset that the person ticked.
#[derive(Clone, Debug, Deserialize)]
pub struct Picked {
    pub dataset: String,
    /// The dimension and the name of each.
    pub categories: Vec<(String, String)>,
}

/// What was ticked, each as a variable of its own, for offer_data and offer_more.
/// `taken` are the names of fields that are there.
pub(crate) fn variables(picked: &[Picked], taken: &[String]) -> Vec<serde_json::Value> {
    let mut names: Vec<String> = taken.iter().map(|t| t.to_uppercase()).collect();
    let ticks = picked.iter().flat_map(|p| p.categories.iter().map(move |c| (p, c)));
    ticks.map(|(p, (dimension, category))| {
        let name = field_name(category);
        let free = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name}_{n}") }).find(|n| !names.contains(n)).expect("some number is free");
        names.push(free.clone());
        json!({ "name": free, "categories": [format!("{dimension}: {category}")], "dataset": p.dataset })
    }).collect()
}

/// A short name for a field, from the last part of a category that says enough.
fn field_name(category: &str) -> String {
    let last = category.rsplit(':').map(str::trim).find(|part| part.len() > 3).unwrap_or(category);
    let mut name = String::new();
    for word in last.to_uppercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        if name.len() + word.len() > 25 {
            break;
        }
        if !name.is_empty() {
            name.push('_');
        }
        name += word;
    }
    if name.starts_with(|c: char| c.is_ascii_alphabetic()) { name } else { format!("N_{name}").trim_end_matches('_').to_owned() }
}

/// The categories, or everyone where the name of the field can mean nothing
/// else, such as POP_2019. The person sees in the offer what is counted.
fn meant(v: &Wanted) -> Vec<Text> {
    const EVERYONE: [&str; 9] = ["pop", "population", "total", "all", "people", "persons", "residents", "households", "everyone"];
    let name = v.name.to_lowercase();
    // POP2019 and POP_2019 are the same.
    let mut words = name.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).peekable();
    let year = name.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).all(|n| n.len() == 4);
    if v.categories.is_empty() && year && words.peek().is_some() && words.all(|w| EVERYONE.contains(&w)) {
        return vec![Text::from("total".to_owned())];
    }
    v.categories.clone()
}

pub(crate) fn offer_data(workshop: &Workshop, a: OfferData, control: &Control) -> Answer {
    let Some(desk) = workshop.desk() else { return input("nobody is there to agree to a download") };
    let name = tidy(&a.project);
    let name = plain_name(&name)?.to_owned();
    if workshop.folder().join(format!("{name}.gpkg")).exists() {
        return input("a project with this name exists; choose another name");
    }
    if a.places.is_empty() {
        return input("say in places which part of the UK the question is about");
    }
    if a.variables.is_empty() {
        return input("choose at least one variable; without one there is nothing to design zones by");
    }
    if a.moves && a.areas != Level::Districts {
        return input("moves of people are there only between districts; use districts as areas, or leave the moves out");
    }
    check_names(&a.variables, &[])?;

    // What there is, without downloading any of it.
    let columns: Vec<Column> = a.variables.iter().map(|v| nomis::column(&v.name, &v.dataset, &meant(v), v.time.as_deref(), a.areas, control)).collect::<Result<_, _>>()?;
    check_different(&columns, &a.variables)?;
    let mut countries = vec!['E', 'W', 'S', 'N'];
    countries.retain(|c| columns.iter().all(|x| x.dataset.countries().contains(c)) && (!a.moves || "EW".contains(*c)));
    let places = ons::places(&a.places, control)?;
    let first = &columns[0].dataset;
    let used = match (a.areas, first.geography(a.areas)) {
        (Level::Districts | Level::Counties, Some((geography, year))) => Some((nomis::codes(first, geography, control)?, year)),
        _ => None,
    };
    let areas = ons::areas(a.areas, &places, &countries, used.as_ref().map(|(codes, year)| (codes, *year)), control)?;
    if areas.count > MOST_AREAS {
        return input(format!("these are {} areas; choose a smaller place or larger areas", areas.count));
    }
    if areas.count < 3 {
        return input(format!("this place has only {} of these areas; choose smaller areas, such as lsoa, or a larger place", areas.count));
    }

    let place = places.iter().map(|p| p.title.as_str()).collect::<Vec<_>>().join(", ");
    let mut items = vec![Item {
        kind: "boundaries", title: format!("{}, {}", a.areas.title(), areas.edition.when), detail: format!("{} areas: {place}", areas.count),
        source: "Office for National Statistics", licence: LICENCE, address: areas.edition.address(), copied: None, needed: true,
    }];
    items.extend(columns.iter().zip(&a.variables).map(|(c, v)| variable_item(c, &v.name)));
    if a.moves {
        items.push(moves_item());
    }

    let accepted: HashSet<usize> = desk.ask(&name, false, &items, control)?.into_iter().collect();
    let kept: Vec<usize> = (0..columns.len()).filter(|i| accepted.contains(&(i + 1))).collect();
    if !accepted.contains(&0) || kept.is_empty() {
        return Ok(json!({ "downloaded": false, "why": DECLINED }));
    }
    let chosen: Vec<(&str, &Column)> = kept.iter().map(|&i| (a.variables[i].name.as_str(), &columns[i])).collect();
    let moves = a.moves && accepted.contains(&(items.len() - 1));
    let left_out: Vec<&str> = items.iter().enumerate().filter(|(i, _)| !accepted.contains(i)).map(|(_, item)| item.title.as_str()).collect();

    let folder = new_folder(&workshop.folder().join("Data"), &name)?;
    let taken: Vec<&Item> = items.iter().enumerate().filter(|(i, _)| accepted.contains(i)).map(|(_, item)| item).collect();
    let path = workshop.folder().join(format!("{name}.gpkg"));
    if path.exists() {
        return input("a project with this name was made in the meantime; choose another name");
    }
    match build(&path, &folder, &areas, &chosen, moves, &taken, control) {
        Ok(empty) => {
            workshop.touch(&path);
            let mut found = projects::summary(&Project::open(&path)?)?;
            found["downloaded"] = true.into();
            found["files"] = folder.display().to_string().into();
            if !left_out.is_empty() {
                found["left_out_by_the_person"] = left_out.into();
            }
            if let Some(note) = lacks_total(&chosen) {
                found["note"] = note.into();
            }
            if empty > 0 {
                found["warning"] = format!("{empty} areas have no value in some field, so goals cannot use that field").into();
            }
            Ok(found)
        }
        Err(e) => {
            // It was made just now, and nothing in it is of use alone.
            let _ = std::fs::remove_dir_all(&folder);
            Err(e)
        }
    }
}

/// Shares need a total of the same people, homes or households. Models tend
/// to divide by the population, whatever was counted.
fn lacks_total(columns: &[(&str, &Column)]) -> Option<String> {
    let part = columns.iter().find(|(_, c)| !c.everyone && !columns.iter().any(|(_, t)| t.everyone && t.dataset.name == c.dataset.name && t.time == c.time))?;
    Some(format!("For shares of {}, divide by the total of the same dataset, and not by another field. If the project lacks it, first get it with offer_more: {}", part.0, json!({ "dataset": part.1.dataset.id, "categories": ["total"], "time": part.1.time })))
}

fn check_names(variables: &[Wanted], taken: &[&str]) -> Result<(), Error> {
    let mut seen = HashSet::new();
    for v in variables {
        let good = v.name.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && v.name.len() <= 30 && v.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !good || !seen.insert(v.name.to_lowercase()) {
            return input(format!("{} cannot be the name of a field; use different names of up to 30 letters, digits and _", v.name));
        }
        if taken.iter().any(|t| t.eq_ignore_ascii_case(&v.name)) {
            return input(format!("the project has a field {} already. Use it only if describe_project shows that it holds what is meant; otherwise choose another name", v.name));
        }
    }
    Ok(())
}

/// Two fields with the same numbers are a mistake in the categories.
fn check_different(columns: &[Column], variables: &[Wanted]) -> Result<(), Error> {
    for (i, a) in columns.iter().enumerate() {
        if let Some(j) = columns[..i].iter().position(|b| a.same(b)) {
            return input(format!("nothing was downloaded: {} and {} are the same data ({}); correct the categories, or leave one out", variables[j].name, variables[i].name, a.about));
        }
    }
    Ok(())
}

/// Finds what the project has already, under any name: which column, and the field that is the same.
fn known(layer: &Layer, codes: &[String], values: &[HashMap<String, f64>]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (i, new) in values.iter().enumerate() {
        let new: Vec<Option<f64>> = codes.iter().map(|c| value(new, c)).collect();
        if new.iter().flatten().all(|v| *v == 0.0) {
            continue;
        }
        let same = layer.columns.iter().find(|c| c.values.iter().zip(&new).all(|(old, new)| match (old, new) {
            (Cell::Integer(a), Some(b)) => *a as f64 == *b,
            (Cell::Number(a), Some(b)) => a == b,
            (Cell::Missing, None) => true,
            _ => false,
        }));
        if let Some(same) = same {
            found.push((i, same.name.clone()));
        }
    }
    found
}

fn value(values: &HashMap<String, f64>, code: &str) -> Option<f64> {
    values.get(code).or_else(|| values.get(ons::other_code(code)?)).copied()
}

fn variable_item(column: &Column, name: &str) -> Item {
    Item {
        kind: "variable", title: format!("{name}: {}", column.about), detail: format!("{}, {}", column.dataset.name, column.time),
        source: "Nomis, Office for National Statistics", licence: LICENCE, address: column.address(), copied: None, needed: false,
    }
}

fn moves_item() -> Item {
    Item {
        kind: "moves", title: "Moves between districts".into(), detail: "England and Wales, year to June 2025, 1 MB".into(),
        source: "Office for National Statistics", licence: LICENCE, address: MOVES.into(), copied: cfg!(target_family = "wasm").then_some(COPIED), needed: false,
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OfferMore {
    /// Name or full path of the project.
    project: String,
    /// The variables. For shares and rates, also add the total from the same dataset and year, which is its usual category, unless the project has it.
    #[serde(default)]
    variables: Vec<Wanted>,
    /// Also get moves of people between districts, for the year to June 2025. Only for districts of England and Wales with the codes of 2023.
    #[serde(default)]
    moves: bool,
    /// With moves: field with the population, for rates. One of the project or of the variables.
    population: Option<String>,
}

/// The areas' official codes: the ids, or else a field that holds them.
fn official_codes(layer: &Layer, control: &Control) -> Result<Option<(Vec<String>, Level)>, Error> {
    let fields = layer.columns.iter().map(|c| c.values.iter().map(|v| v.text().unwrap_or_default().trim().to_owned()).collect::<Vec<_>>());
    for codes in std::iter::once(layer.ids.clone()).chain(fields) {
        if let Some(level) = ons::level_of(&codes) {
            return Ok(Some((codes, level)));
        }
        if let Some(new) = ons::renewed(&codes, control)? {
            return Ok(Some((new, Level::Districts)));
        }
    }
    Ok(None)
}

pub(crate) fn offer_more(workshop: &Workshop, a: OfferMore, control: &Control) -> Answer {
    let Some(desk) = workshop.desk() else { return input("nobody is there to agree to a download") };
    if a.variables.is_empty() && !a.moves {
        return input("choose at least one variable");
    }
    if a.population.is_some() && !a.moves {
        return input("population is only for moves");
    }
    // Also makes sure that it may be changed.
    let project = workshop.change(&a.project)?;
    let layer = project.layer()?;
    let taken: Vec<&str> = layer.columns.iter().map(|c| c.name.as_str()).collect();
    let Some((codes, level)) = official_codes(&layer, control)? else {
        return input("the areas of this project have no official UK codes such as E01011264 or 00DA, so data cannot be matched to them");
    };
    if a.moves && (level != Level::Districts || codes != layer.ids) {
        return input("moves of people can be had only for the year to June 2025, between the districts of 2023, and the areas of this project are others");
    }
    let mut columns = Vec::new();
    let mut editions: HashMap<String, (String, usize)> = HashMap::new();
    let mut lacking = Vec::new();
    for v in &a.variables {
        let column = nomis::column(&v.name, &v.dataset, &meant(v), v.time.as_deref(), level, control)?;
        let key = v.dataset.trim().to_uppercase();
        if !editions.contains_key(&key) {
            let (geography, missing) = column.dataset.geography_of(level, &codes, control)?;
            editions.insert(key.clone(), (geography.to_owned(), missing));
        }
        let (geography, missing) = &editions[&key];
        columns.push(column.at(geography));
        lacking.push(*missing);
    }
    // After the categories, since a name that is taken may stand for something else.
    check_names(&a.variables, &taken)?;
    check_different(&columns, &a.variables)?;
    let mut items: Vec<Item> = columns.iter().zip(&a.variables).map(|(c, v)| variable_item(c, &v.name)).collect();
    // Told before the person decides: districts that merged since, for example.
    for (item, missing) in items.iter_mut().zip(&lacking).filter(|(_, m)| **m > 0) {
        item.detail += &format!(". No data for {missing} of the {} areas", codes.len());
    }
    if a.moves {
        items.push(moves_item());
    }
    let path = project.path().to_owned();
    drop(project);
    let name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());

    let accepted: HashSet<usize> = desk.ask(&name, true, &items, control)?.into_iter().filter(|i| *i < items.len()).collect();
    if accepted.is_empty() {
        return Ok(json!({ "downloaded": false, "why": DECLINED }));
    }
    let mut chosen: Vec<(&str, &Column)> = columns.iter().enumerate().filter(|(i, _)| accepted.contains(i)).map(|(i, c)| (a.variables[i].name.as_str(), c)).collect();
    let moves = a.moves && accepted.contains(&(items.len() - 1));
    let taken: Vec<&Item> = items.iter().enumerate().filter(|(i, _)| accepted.contains(i)).map(|(_, item)| item).collect();
    let folder = new_folder(&workshop.folder().join("Data"), plain_name(&name).unwrap_or("Project"))?;
    let few = (matches!(level, Level::OutputAreas | Level::Lsoa | Level::Msoa) && codes.len() <= 4000).then_some(&codes[..]);
    let mut there = Vec::new();
    let mut add = || -> Result<usize, Error> {
        let steps = chosen.len() + usize::from(moves);
        let mut values = Vec::new();
        for (_, column) in &chosen {
            values.push(column.values(few, control)?);
            control.reach(values.len(), steps);
        }
        // Fields that are there already are left out, and the others added.
        for (i, field) in known(&layer, &codes, &values).into_iter().rev() {
            let (name, column) = chosen.remove(i);
            values.remove(i);
            there.push(format!("{name} ({}) has the same numbers as the field {field}, which the project has already", column.about));
        }
        if chosen.is_empty() && !moves {
            return input(format!("nothing was added: {}. If something else was meant, the categories are wrong", there.join("; ")));
        }
        let mut project = Project::open(&path)?;
        // Everything is there before the project is touched.
        if moves {
            std::fs::write(folder.join("moves.xlsx"), web::get(MOVES_FILE, &[], control)?)?;
        }
        let mut empty = 0;
        if !chosen.is_empty() {
            empty = write_table(&folder, &layer.ids, &codes, &chosen, &values)?;
            if empty == layer.len() {
                return input("the data have no numbers for the areas of this project");
            }
            add_table(&mut project, &folder, &chosen)?;
        }
        if moves {
            // The field may be one that the person left out.
            let population = a.population.clone().filter(|p| layer.columns.iter().any(|c| c.name.eq_ignore_ascii_case(p)) || chosen.iter().any(|c| c.0.eq_ignore_ascii_case(p)));
            add_moves(&mut project, &folder, population.or_else(|| population_among(&chosen)))?;
        }
        write_sources(&folder, &taken)?;
        Ok(empty)
    };
    let empty = match add() {
        Ok(empty) => empty,
        Err(e) => {
            // Made just now. If fields were added already, the project keeps its own copy.
            let _ = std::fs::remove_dir_all(&folder);
            return Err(e);
        }
    };
    let mut found = projects::summary(&Project::open(&path)?)?;
    found["downloaded"] = true.into();
    found["added"] = chosen.iter().map(|(name, c)| format!("{name}: {}", c.about)).chain(moves.then(|| "Moves between districts".to_owned())).collect();
    if !there.is_empty() {
        found["not_added"] = there.into();
    }
    if let Some(note) = lacks_total(&chosen) {
        found["note"] = note.into();
    }
    if empty > 0 {
        found["warning"] = format!("{empty} of {} areas have no value in some of the new fields, so goals cannot use those fields. The dataset may not cover their country, or has only newer or older boundaries there", codes.len()).into();
    }
    Ok(found)
}

fn new_folder(parent: &Path, name: &str) -> Result<std::path::PathBuf, Error> {
    std::fs::create_dir_all(parent)?;
    for n in 1.. {
        let folder = parent.join(if n == 1 { name.to_owned() } else { format!("{name}_{n}") });
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!("some number is free")
}

/// Downloads what was accepted and makes the project. Gives the number of
/// areas without a value in some field.
fn build(path: &Path, folder: &Path, areas: &Areas, columns: &[(&str, &Column)], moves: bool, taken: &[&Item], control: &Control) -> Result<usize, Error> {
    let steps = 2 + columns.len() + usize::from(moves);
    let mut step = 0;
    let mut next = || {
        step += 1;
        control.reach(step * areas.count, steps * areas.count);
    };
    let map = folder.join("boundaries.geojson");
    ons::save(areas, &map, control, |n| control.reach(n, steps * areas.count))?;
    next();

    let mut values = Vec::new();
    for (_, column) in columns {
        values.push(column.values(areas.few(), control)?);
        next();
    }
    let options = ReadOptions { id_field: Some(areas.edition.code.clone()), ..Default::default() };
    whole_or_none(path, &map, &options, |project| {
        let layer = project.layer()?;
        let empty = write_table(folder, &layer.ids, &layer.ids, columns, &values)?;
        add_table(project, folder, columns)?;
        if moves {
            std::fs::write(folder.join("moves.xlsx"), web::get(MOVES_FILE, &[], control)?)?;
            add_moves(project, folder, population_among(columns))?;
            next();
        }
        write_sources(folder, taken)?;
        Ok(empty)
    })
}

/// Makes a project and fills it. If that fails the project is removed, but
/// never one that the person made under this name during the download.
fn whole_or_none<T>(path: &Path, map: &Path, options: &ReadOptions, fill: impl FnOnce(&mut Project) -> Result<T, Error>) -> Result<T, Error> {
    let mut project = Project::create(path, map, options, &Fields::All)?;
    let filled = fill(&mut project);
    drop(project);
    if filled.is_err() {
        let _ = std::fs::remove_file(path);
    }
    filled
}

/// Writes `variables.csv`, with the ids of the project. Gives the number of
/// areas without a value in some field.
fn write_table(folder: &Path, ids: &[String], codes: &[String], columns: &[(&str, &Column)], values: &[HashMap<String, f64>]) -> Result<usize, Error> {
    let mut table = csv::Writer::from_path(folder.join("variables.csv")).map_err(written)?;
    table.write_record(std::iter::once("CODE").chain(columns.iter().map(|c| c.0))).map_err(written)?;
    let mut empty = 0;
    for (id, code) in ids.iter().zip(codes) {
        let row: Vec<String> = values.iter().map(|v| value(v, code).map_or(String::new(), |v| v.to_string())).collect();
        empty += usize::from(row.iter().any(String::is_empty));
        table.write_record(std::iter::once(id).chain(&row)).map_err(written)?;
    }
    table.flush()?;
    Ok(empty)
}

fn add_table(project: &mut Project, folder: &Path, columns: &[(&str, &Column)]) -> Result<(), Error> {
    let names = columns.iter().map(|c| c.0.to_owned()).collect();
    project.add_fields(&folder.join("variables.csv"), Some("CODE"), None, &Fields::Named(names))?;
    Ok(())
}

fn population_among(columns: &[(&str, &Column)]) -> Option<String> {
    columns.iter().find(|c| c.1.dataset.name.starts_with("Population estimates") && c.1.about.starts_with("Total, All Ages")).map(|c| c.0.to_owned())
}

fn add_moves(project: &mut Project, folder: &Path, population: Option<String>) -> Result<(), Error> {
    // In this table each column is a place that people moved from, and
    // Scotland and Northern Ireland are single places.
    let options = FlowOptions { sheet: Some(MOVES_SHEET.into()), swap: true, leave_out: true, population, ..Default::default() };
    project.add_flows("Moves 2025", &folder.join("moves.xlsx"), &options, false)?;
    Ok(())
}

fn write_sources(folder: &Path, taken: &[&Item]) -> Result<(), Error> {
    let mut sources = csv::Writer::from_path(folder.join("sources.csv")).map_err(written)?;
    sources.write_record(["What", "Detail", "Source", "Licence", "Address"]).map_err(written)?;
    for item in taken {
        sources.write_record([&item.title, &item.detail, item.source, item.licence, &item.address]).map_err(written)?;
    }
    sources.flush()?;
    Ok(())
}

fn written(e: csv::Error) -> Error {
    Error::Input(format!("a table could not be written: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_become_a_field_each() {
        let picked = [
            Picked { dataset: "NM_1_1".into(), categories: vec![("tenure".into(), "Owned: Owns outright".into()), ("tenure".into(), "Social rented".into())] },
            Picked { dataset: "NM_2_1".into(), categories: vec![("health".into(), "Fair health".into()), ("rooms".into(), "2 rooms".into()), ("long".into(), "Europe: Non-EU countries - All other non-EU countries of a long name".into())] },
        ];
        let found = variables(&picked, &["fair_health".into()]);
        let names: Vec<&str> = found.iter().map(|v| v["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["OWNS_OUTRIGHT", "SOCIAL_RENTED", "FAIR_HEALTH_2", "N_2_ROOMS", "NON_EU_COUNTRIES_ALL_OTHER"]);
        assert_eq!(found[0]["categories"], json!(["tenure: Owned: Owns outright"]));
        let wanted: Vec<Wanted> = serde_json::from_value(found.into()).unwrap();
        assert!(check_names(&wanted, &["fair_health"]).is_ok());
    }

    #[test]
    fn everyone_is_meant_only_where_the_name_says_so() {
        let wanted = |name: &str| Wanted { name: name.into(), categories: vec![], dataset: "NM_1_1".into(), time: None };
        for name in ["POP", "POP_2019", "pop2019", "TOTAL_POP", "ALL_HOUSEHOLDS"] {
            assert_eq!(meant(&wanted(name)).len(), 1, "{name}");
        }
        for name in ["BAD_HEALTH", "POP_65", "POP65PLUS", "BAD_HEALTH_TOTAL", "UNEMPLOYED", "A_2019"] {
            assert!(meant(&wanted(name)).is_empty(), "{name}");
        }
        assert_eq!(tidy(" Liverpool & Wirral: 65+ "), "Liverpool and Wirral 65 plus");
    }

    #[test]
    fn a_failed_download_leaves_nothing_and_spares_what_was_there() {
        let folder = tempfile::tempdir().unwrap();
        let (path, map) = (folder.path().join("p.gpkg"), folder.path().join("map.geojson"));
        let square = |x: i32| json!({ "type": "Feature", "properties": { "code": format!("A{x}") }, "geometry": { "type": "Polygon", "coordinates": [[[x, 0], [x + 1, 0], [x + 1, 1], [x, 1], [x, 0]]] } });
        std::fs::write(&map, json!({ "type": "FeatureCollection", "features": [square(0), square(1)] }).to_string()).unwrap();
        let options = ReadOptions { id_field: Some("code".into()), ..Default::default() };
        let failed = || whole_or_none(&path, &map, &options, |_| input::<()>("no connection"));
        assert!(failed().unwrap_err().to_string().contains("no connection"));
        assert!(!path.exists());
        assert_eq!(whole_or_none(&path, &map, &options, |p| Ok(p.layer()?.len())).unwrap(), 2);
        // Now there is a project of the person.
        let before = std::fs::read(&path).unwrap();
        assert!(failed().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}
