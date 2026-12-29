//! Migration flows: how many people moved from one area to another. A pair of
//! areas has two flows, one each way, and need not be neighbours.

use crate::{
    error::{Error, input},
    layer::{Layer, fingerprint},
    project::{Project, has_table, json, parse},
    spec::Spec,
    table::{Column, Value, column, read_rows},
};
use csv::StringRecord;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, path::Path};

/// Added by the first flows, so that projects made by earlier versions still open.
const FLOW_TABLES: &str = "CREATE TABLE IF NOT EXISTS zds_flow_set (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, path TEXT NOT NULL, sha256 TEXT NOT NULL,
  settings TEXT NOT NULL, report TEXT NOT NULL, app_version TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE IF NOT EXISTS zds_flow (
  flow_set_id INTEGER NOT NULL REFERENCES zds_flow_set(id), origin INTEGER NOT NULL, destination INTEGER NOT NULL,
  movers REAL NOT NULL, PRIMARY KEY (flow_set_id, origin, destination)) WITHOUT ROWID;";

/// Movers from the first area to the second. Areas are numbered from 0.
pub type Flow = (u32, u32, f64);

/// How to read a file of flows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlowOptions {
    /// Sheet of an Excel workbook, if it has several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// Columns of a list. They are found by their contents if not given.
    pub origin: Option<String>,
    pub destination: Option<String>,
    pub movers: Option<String>,
    /// Field of the map with the codes that the file uses, if not the area ids.
    pub code_field: Option<String>,
    /// The file has origins and destinations the other way round.
    pub swap: bool,
    /// Leave out flows from or to places that are not on the map.
    pub leave_out: bool,
    /// Add up rows for the same two areas in the same direction.
    pub add_repeats: bool,
    /// Take flows below 0 as 0.
    pub zero_negatives: bool,
    /// Field with the people that rates are for, such as those of the same year.
    pub population: Option<String>,
}

/// A place in the file that is not on the map, with the movers that go with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outside {
    pub code: String,
    /// What the file calls it, if it says.
    pub label: Option<String>,
    pub is_origin: bool,
    pub movers: f64,
}

/// What a file of flows holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowReport {
    /// Columns used for origin, destination and movers, or `None` for a square table.
    pub columns: Option<[String; 3]>,
    /// What a square table says in its corner, which often tells whether the
    /// origins are its rows, as assumed, or its columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<String>,
    /// Movers in the file, whatever their places.
    pub total: f64,
    /// Movers between different areas of the map.
    pub between: f64,
    /// Movers inside areas of the map.
    pub inside: f64,
    /// Areas with movers inside them.
    pub inside_areas: usize,
    /// Counted to the map from codes not on it, and from the map to such codes.
    /// They need not be movers: censuses list people who stayed here too.
    pub arriving: f64,
    pub leaving: f64,
    /// Places that are not on the map, the largest first.
    pub outside: Vec<Outside>,
    /// Pairs of areas with movers both ways, and one way only.
    pub both_ways: usize,
    pub one_way: usize,
    /// Areas that nobody moved from or to.
    pub unused_areas: usize,
    /// The largest flows, as area ids.
    pub largest: Vec<(String, String, f64)>,
    pub repeats: usize,
    pub negatives: usize,
    pub lowest: f64,
    pub blanks: usize,
    /// Numbers written with commas between thousands.
    pub thousands: usize,
}

impl FlowReport {
    /// What needs a decision before the flows can be kept.
    pub fn problems(&self, options: &FlowOptions) -> Vec<String> {
        let mut found = Vec::new();
        if !self.outside.is_empty() && !options.leave_out {
            let movers: f64 = self.total - self.between - self.inside;
            found.push(format!("{} codes are not on the map, with a count of {movers:.0} in all; leave them out, or correct the file", self.outside.len()));
        }
        if self.repeats > 0 && !options.add_repeats {
            found.push(format!("{} rows repeat an earlier origin and destination; add them up, or correct the file", self.repeats));
        }
        if self.negatives > 0 && !options.zero_negatives {
            found.push(format!("{} flows are below 0, down to {}; take them as 0, or correct the file", self.negatives, self.lowest));
        }
        found
    }
}

/// Flows kept in a project.
#[derive(Debug, Clone, Serialize)]
pub struct FlowSet {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub created_at: String,
    pub options: FlowOptions,
    pub report: FlowReport,
}

/// Reads flows from a CSV file or Excel workbook: a list with a header and a row for each origin
/// and destination, or a square table with origins as rows. Pairs that are not
/// in the file have no movers.
pub fn read_flows(path: &Path, layer: &Layer, options: &FlowOptions) -> Result<(Vec<Flow>, FlowReport), Error> {
    flows_in(&filled_rows(path, options)?, layer, options)
}

/// A first look at a file of flows, before it is known how to read it.
#[derive(Debug, Clone, Serialize)]
pub struct FlowLook {
    /// Cells of the first row, which are the columns of a list.
    pub columns: Vec<String>,
    /// Field of the map whose codes the file uses, if not the area ids.
    pub code_field: Option<String>,
    pub report: Option<FlowReport>,
    /// Why the file could not be read this way.
    pub error: Option<String>,
}

/// Looks at a file of flows. If its codes are not the area ids and no field was
/// chosen, the field that has most of the codes is tried.
pub fn look_at_flows(path: &Path, layer: &Layer, options: &FlowOptions) -> Result<FlowLook, Error> {
    let rows = filled_rows(path, options)?;
    let columns = rows.first().map(|r| r.iter().map(str::to_owned).collect()).unwrap_or_default();
    let mut code_field = options.code_field.clone();
    let mut read = flows_in(&rows, layer, options);
    if read.is_err() && code_field.is_none() {
        // The first rows are enough to tell the fields apart.
        let cells: HashSet<&str> = rows.iter().take(2000).flatten().collect();
        let known = |c: &Column| {
            let codes: HashSet<String> = c.values.iter().filter_map(Value::text).collect();
            // Codes that areas share cannot say which area is meant.
            if codes.len() < layer.len() { 0 } else { codes.iter().filter(|code| cells.contains(&code[..])).count() }
        };
        let best = layer.columns.iter().map(|c| (known(c), &c.name)).rev().max_by_key(|c| c.0).filter(|c| c.0 > 1);
        if let Some((_, name)) = best {
            let other = flows_in(&rows, layer, &FlowOptions { code_field: Some(name.clone()), ..options.clone() });
            if other.is_ok() {
                (read, code_field) = (other, Some(name.clone()));
            }
        }
    }
    let (report, error) = match read {
        Ok((_, report)) => (Some(report), None),
        Err(e) => (None, Some(e.to_string())),
    };
    Ok(FlowLook { columns, code_field, report, error })
}

fn filled_rows(path: &Path, options: &FlowOptions) -> Result<Vec<StringRecord>, Error> {
    let mut rows = read_rows(path, options.sheet.as_deref())?;
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    Ok(rows)
}

fn flows_in(rows: &[StringRecord], layer: &Layer, options: &FlowOptions) -> Result<(Vec<Flow>, FlowReport), Error> {
    let codes = match &options.code_field {
        None => layer.ids.clone(),
        Some(field) => {
            let column = column(&layer.columns, field)?;
            column.values.iter().map(|v| v.text().unwrap_or_default()).collect()
        }
    };
    let mut place: HashMap<&str, u32> = HashMap::new();
    for (i, code) in (0..).zip(&codes) {
        if !code.is_empty() && place.insert(code, i).is_some() {
            return input(format!("more than one area has the code {code}, so flows cannot be matched by it"));
        }
    }
    let mut reading = Reading { place, options, flows: Vec::new(), outside: HashMap::new(), report: FlowReport::default() };
    match square(rows, &reading.place) {
        Some((head, key)) if options.origin.is_none() && options.destination.is_none() && options.movers.is_none() => {
            let corner = rows[..=head].iter().flat_map(|row| row.iter().take(key + 1)).filter(|c| !c.is_empty());
            reading.report.corner = Some(corner.collect::<Vec<_>>().join(" | ")).filter(|c| !c.is_empty());
            for row in rows[head + 1..].iter().filter(|row| !row[key].is_empty()) {
                for (j, code) in rows[head].iter().enumerate().skip(key + 1).filter(|(_, code)| !code.is_empty()) {
                    reading.add([&row[key], code], [None, None], &row[j])?;
                }
            }
        }
        _ => reading.list(rows)?,
    }
    reading.finish(&layer.ids)
}

struct Reading<'a> {
    place: HashMap<&'a str, u32>,
    options: &'a FlowOptions,
    flows: Vec<Flow>,
    /// Movers by code and whether it is an origin.
    outside: HashMap<(String, bool), (Option<String>, f64)>,
    report: FlowReport,
}

impl Reading<'_> {
    fn list(&mut self, rows: &[StringRecord]) -> Result<(), Error> {
        let Some((header, rows)) = rows.split_first() else { return input("the file is empty") };
        if header.iter().any(|name| self.place.contains_key(name)) {
            return input("the first row must hold names of columns, not data");
        }
        let names = || header.iter().collect::<Vec<_>>().join(", ");
        let find = |name: &Option<String>| -> Result<Option<usize>, Error> {
            let Some(name) = name else { return Ok(None) };
            let at = header.iter().position(|h| h.eq_ignore_ascii_case(name));
            at.map(Some).ok_or_else(|| Error::Input(format!("there is no column called {name}; the columns are {}", names())))
        };
        let (origin, destination) = (find(&self.options.origin)?, find(&self.options.destination)?);
        let movers = match find(&self.options.movers)? {
            Some(at) => at,
            None => {
                let usual = ["count", "movers", "migrants", "flow", "flows", "value", "obs_value", "number", "people", "persons", "moves", "total"];
                header.iter().position(|h| usual.contains(&&h.to_lowercase()[..])).unwrap_or(header.len() - 1)
            }
        };
        let (origin, destination) = match (origin, destination) {
            (Some(o), Some(d)) => (o, d),
            (o, d) => {
                let known = |at: usize| rows.iter().filter(|r| self.place.contains_key(&r[at])).count();
                let free = (0..header.len()).filter(|&at| at != movers && Some(at) != o && Some(at) != d);
                let codes: Vec<usize> = free.filter(|&at| 5 * known(at) >= rows.len() && !rows.is_empty()).collect();
                match (o, d, &codes[..]) {
                    (Some(o), None, &[d]) => (o, d),
                    (None, Some(d), &[o]) => (o, d),
                    (None, None, &[a, b]) => {
                        let says = |at: usize, word: &str| header[at].to_lowercase().contains(word);
                        if says(a, "dest") || says(b, "orig") { (b, a) } else { (a, b) }
                    }
                    (None, None, []) => return input("no column holds the codes of areas on this map; choose the field of the map that has the file's codes"),
                    _ => return input(format!("it is not clear which columns are the origin and the destination; choose them from {}", names())),
                }
            }
        };
        if origin == destination || origin == movers || destination == movers {
            return input("origin, destination and movers must be three different columns");
        }
        self.report.columns = Some([origin, destination, movers].map(|at| header[at].to_owned()));
        // Tables often name each place in the column after its code.
        let label = |at: usize| (at + 1 < header.len() && ![origin, destination, movers].contains(&(at + 1))).then_some(at + 1);
        let labels = [label(origin), label(destination)];
        for row in rows {
            self.add([&row[origin], &row[destination]], labels.map(|at| at.map(|at| &row[at])), &row[movers])?;
        }
        Ok(())
    }

    fn add(&mut self, mut codes: [&str; 2], mut labels: [Option<&str>; 2], cell: &str) -> Result<(), Error> {
        let movers = match number(cell) {
            Some((movers, thousands)) => {
                self.report.thousands += usize::from(thousands);
                movers
            }
            // A dash is how tables mark what does not apply, such as moves inside an area.
            None if matches!(cell, "" | "-" | "–" | "—") => {
                self.report.blanks += 1;
                0.0
            }
            None => return input(format!("\"{cell}\" is not a number of movers (from {} to {})", codes[0], codes[1])),
        };
        if self.options.swap {
            codes.swap(0, 1);
            labels.swap(0, 1);
        }
        if movers < 0.0 {
            self.report.negatives += 1;
            self.report.lowest = self.report.lowest.min(movers);
        }
        let movers = movers.max(0.0);
        self.report.total += movers;
        let found = codes.map(|code| self.place.get(code).copied());
        for i in 0..2 {
            // An empty square table row or column for a foreign place says nothing.
            if found[i].is_none() && movers > 0.0 {
                let entry = self.outside.entry((codes[i].to_owned(), i == 0)).or_insert_with(|| (labels[i].map(str::to_owned), 0.0));
                entry.1 += movers;
            }
        }
        match found {
            [Some(a), Some(b)] => self.flows.push((a, b, movers)),
            [None, Some(_)] => self.report.arriving += movers,
            [Some(_), None] => self.report.leaving += movers,
            [None, None] => {}
        }
        Ok(())
    }

    fn finish(self, ids: &[String]) -> Result<(Vec<Flow>, FlowReport), Error> {
        let Self { mut flows, outside, mut report, .. } = self;
        if flows.is_empty() {
            return input("no row has both places on this map");
        }
        flows.sort_by_key(|f| (f.0, f.1));
        let rows = flows.len();
        flows.dedup_by(|next, kept| {
            let same = (next.0, next.1) == (kept.0, kept.1);
            if same {
                kept.2 += next.2;
            }
            same
        });
        report.repeats = rows - flows.len();
        flows.retain(|f| f.2 > 0.0);
        let there: HashSet<(u32, u32)> = flows.iter().map(|f| (f.0, f.1)).collect();
        let mut used = vec![false; ids.len()];
        for &(a, b, movers) in &flows {
            used[a as usize] = true;
            used[b as usize] = true;
            if a == b {
                report.inside += movers;
                report.inside_areas += 1;
            } else {
                report.between += movers;
                match there.contains(&(b, a)) {
                    true => report.both_ways += usize::from(a < b),
                    false => report.one_way += 1,
                }
            }
        }
        report.unused_areas = used.iter().filter(|u| !**u).count();
        let mut largest: Vec<&Flow> = flows.iter().filter(|f| f.0 != f.1).collect();
        largest.sort_by(|a, b| b.2.total_cmp(&a.2));
        report.largest = largest.iter().take(3).map(|f| (ids[f.0 as usize].clone(), ids[f.1 as usize].clone(), f.2)).collect();
        report.outside = outside.into_iter().map(|((code, is_origin), (label, movers))| Outside { code, label, is_origin, movers }).collect();
        report.outside.sort_by(|a, b| b.movers.total_cmp(&a.movers).then_with(|| (&a.code, a.is_origin).cmp(&(&b.code, b.is_origin))));
        Ok((flows, report))
    }
}

/// Finds the row and column of codes if this is a square table: each area
/// stands once in both, and names may come before the codes. The map may hold
/// only a small part of the places, if rows and columns are the same places.
fn square(rows: &[StringRecord], place: &HashMap<&str, u32>) -> Option<(usize, usize)> {
    // All places, and how many of them are on the map. None if one of those stands there twice.
    fn places<'a>(cells: impl Iterator<Item = &'a str>, place: &HashMap<&str, u32>) -> Option<(HashSet<&'a str>, usize, usize)> {
        let (mut all, mut count, mut known) = (HashSet::new(), 0, 0);
        for cell in cells.filter(|c| !c.is_empty()) {
            count += 1;
            let is_new = all.insert(cell);
            if place.contains_key(cell) {
                if !is_new {
                    return None;
                }
                known += 1;
            }
        }
        (known >= 2).then_some((all, count, known))
    }
    let columns = rows.first()?.len();
    (0..rows.len().min(3)).flat_map(|head| (0..columns.min(3)).map(move |key| (head, key))).find(|&(head, key)| {
        if place.contains_key(&rows[head][key]) {
            return false;
        }
        let Some((across, wide, known_across)) = places(rows[head].iter().skip(key + 1), place) else { return false };
        let Some((down, tall, known_down)) = places(rows[head + 1..].iter().map(|row| &row[key]), place) else { return false };
        let mostly_known = 2 * known_across >= wide && 2 * known_down >= tall;
        let same = across.intersection(&down).count();
        mostly_known || (5 * same >= 4 * across.len() && 5 * same >= 4 * down.len())
    })
}

/// A number, and whether it has commas between thousands.
fn number(cell: &str) -> Option<(f64, bool)> {
    let plain = |text: &str| -> Option<f64> {
        let numeric = text.starts_with(|c: char| c.is_ascii_digit() || "-.+".contains(c));
        text.parse().ok().filter(|v: &f64| numeric && v.is_finite())
    };
    if let Some(value) = plain(cell) {
        return Some((value, false));
    }
    let whole = cell.trim_start_matches(['-', '+']).split('.').next()?;
    let mut groups = whole.split(',');
    let digits = |g: &str| g.bytes().all(|b| b.is_ascii_digit());
    let first = groups.next()?;
    let grouped = whole.contains(',') && (1..=3).contains(&first.len()) && digits(first) && groups.all(|g| g.len() == 3 && digits(g));
    let after = cell.split_once('.').is_none_or(|(_, rest)| digits(rest));
    (grouped && after).then(|| plain(&cell.replace(',', "")))?.map(|v| (v, true))
}

/// Movers between areas, added up by zone. Moves inside areas are left out,
/// since most tables lack them.
#[derive(Debug, Clone)]
pub struct Kept {
    /// Movers out of the areas of each zone, wherever they went.
    pub out: Vec<f64>,
    /// Movers into the areas of each zone.
    pub into: Vec<f64>,
    /// Those who stayed in the zone, and so are in both of the others.
    pub inside: Vec<f64>,
}

impl Kept {
    pub fn new(flows: &[Flow], zone_of: &[u32], zones: usize) -> Self {
        let mut kept = Self { out: vec![0.0; zones], into: vec![0.0; zones], inside: vec![0.0; zones] };
        for &(a, b, movers) in flows.iter().filter(|(a, b, _)| a != b) {
            let (from, to) = (zone_of[a as usize] as usize, zone_of[b as usize] as usize);
            kept.out[from] += movers;
            kept.into[to] += movers;
            if from == to {
                kept.inside[from] += movers;
            }
        }
        kept
    }

    /// Share of all moves that stay inside zones, and the share expected if
    /// everyone moved from and to the same areas but at random.
    pub fn shares(&self) -> (f64, f64) {
        let all: f64 = self.out.iter().sum();
        (self.inside.iter().sum::<f64>() / all, self.out.iter().zip(&self.into).map(|(o, i)| o * i / (all * all)).sum())
    }
}

impl Project {
    /// The areas, with the flows that the goals of a design need.
    pub fn layer_for(&self, spec: &Spec) -> Result<Layer, Error> {
        Ok(Layer { flows: self.flows_for(spec)?, ..self.layer()? })
    }

    pub fn flows_for(&self, spec: &Spec) -> Result<Vec<(String, Vec<Flow>)>, Error> {
        let mut found: Vec<(String, Vec<Flow>)> = Vec::new();
        for name in spec.criteria.iter().filter_map(|c| c.aim.flows()) {
            if found.iter().all(|f| f.0 != name) {
                found.push((name.into(), self.flows(name)?));
            }
        }
        Ok(found)
    }

    /// Refuses to change flows that results were made with, since what those
    /// achieve is worked out from them.
    fn check_unused(&self, name: &str) -> Result<(), Error> {
        for (table, what) in [("zds_run", "run"), ("zds_exploration", "curve"), ("zds_study", "study")] {
            if !has_table(&self.db, table)? {
                continue;
            }
            let mut query = self.db.prepare(&format!("SELECT id, settings FROM {table} ORDER BY id"))?;
            let mut rows = query.query([])?;
            while let Some(r) = rows.next()? {
                let spec: Spec = parse(&r.get::<_, String>(1)?)?;
                if spec.criteria.iter().any(|c| c.aim.flows() == Some(name)) {
                    return input(format!("{what} {} was made with the flows {name}, so they are kept as they are; new flows need another name", r.get::<_, i64>(0)?));
                }
            }
        }
        Ok(())
    }

    /// Reads flows and keeps them under a name. `replace` allows a name that is
    /// there already. Nothing is kept while the report has problems.
    pub fn add_flows(&mut self, name: &str, path: &Path, options: &FlowOptions, replace: bool) -> Result<FlowReport, Error> {
        let name = name.trim();
        if name.is_empty() {
            return input("flows need a name, such as the year");
        }
        let layer = self.layer()?;
        if let Some(field) = &options.population {
            layer.numbers(field)?;
        }
        let (flows, report) = read_flows(path, &layer, options)?;
        if let Some(problem) = report.problems(options).into_iter().next() {
            return input(problem);
        }
        self.check_unused(name)?;
        let (hash, full) = (fingerprint(path)?, std::path::absolute(path)?);
        let tx = self.db.transaction()?;
        tx.execute_batch(FLOW_TABLES)?;
        let old: Option<i64> = tx.query_row("SELECT id FROM zds_flow_set WHERE name = ?1", [name], |r| r.get(0)).optional()?;
        if let Some(old) = old {
            if !replace {
                return input(format!("the project already has flows called {name}"));
            }
            crate::scales::remove_of_flows(&tx, old)?;
            tx.execute("DELETE FROM zds_flow WHERE flow_set_id = ?1", [old])?;
            tx.execute("DELETE FROM zds_flow_set WHERE id = ?1", [old])?;
        }
        tx.execute(
            "INSERT INTO zds_flow_set (name, path, sha256, settings, report, app_version) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, full.to_string_lossy(), hash, json(options), json(&report), env!("CARGO_PKG_VERSION")],
        )?;
        let id = tx.last_insert_rowid();
        {
            let mut insert = tx.prepare("INSERT INTO zds_flow VALUES (?1, ?2, ?3, ?4)")?;
            for (origin, destination, movers) in flows {
                insert.execute(params![id, origin + 1, destination + 1, movers])?;
            }
        }
        tx.commit()?;
        Ok(report)
    }

    /// Chooses the field with the people that the rates of a set are for.
    pub fn set_flow_population(&mut self, name: &str, population: Option<String>) -> Result<(), Error> {
        if let Some(field) = &population {
            self.layer()?.numbers(field)?;
        }
        let options = FlowOptions { population, ..self.flow_set(name)?.options };
        self.db.execute("UPDATE zds_flow_set SET settings = ?1 WHERE name = ?2", [json(&options), name.into()])?;
        Ok(())
    }

    /// Takes a set of flows out of the project, with the comparisons made from it.
    pub fn remove_flows(&mut self, name: &str) -> Result<(), Error> {
        let id = self.flow_set(name)?.id;
        self.check_unused(name)?;
        let tx = self.db.transaction()?;
        crate::scales::remove_of_flows(&tx, id)?;
        tx.execute("DELETE FROM zds_flow WHERE flow_set_id = ?1", [id])?;
        tx.execute("DELETE FROM zds_flow_set WHERE id = ?1", [id])?;
        Ok(tx.commit()?)
    }

    /// The sets of flows in the project, in the order they were added.
    pub fn flow_sets(&self) -> Result<Vec<FlowSet>, Error> {
        if !has_table(&self.db, "zds_flow_set")? {
            return Ok(vec![]);
        }
        let mut query = self.db.prepare("SELECT id, name, path, created_at, settings, report FROM zds_flow_set ORDER BY id")?;
        let mut rows = query.query([])?;
        let mut sets = Vec::new();
        while let Some(r) = rows.next()? {
            sets.push(FlowSet {
                id: r.get(0)?,
                name: r.get(1)?,
                path: r.get(2)?,
                created_at: r.get(3)?,
                options: parse(&r.get::<_, String>(4)?)?,
                report: parse(&r.get::<_, String>(5)?)?,
            });
        }
        Ok(sets)
    }

    pub fn flow_set(&self, name: &str) -> Result<FlowSet, Error> {
        let mut sets = self.flow_sets()?;
        match sets.iter().position(|s| s.name == name) {
            Some(at) => Ok(sets.swap_remove(at)),
            None if sets.is_empty() => input("this project has no flows"),
            None => {
                let names: Vec<_> = sets.iter().map(|s| &s.name[..]).collect();
                input(format!("there are no flows called {name}; the project has {}", names.join(", ")))
            }
        }
    }

    /// The flows of a set, by its name.
    pub fn flows(&self, name: &str) -> Result<Vec<Flow>, Error> {
        let set = self.flow_set(name)?;
        let mut query = self.db.prepare("SELECT origin - 1, destination - 1, movers FROM zds_flow WHERE flow_set_id = ?1 ORDER BY origin, destination")?;
        let flows = query.query_map([set.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(flows)
    }
}
