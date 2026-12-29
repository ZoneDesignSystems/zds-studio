//! Studies of all zonings in the project file. The tables are added by the
//! first study, so that projects made by earlier versions still open.

use crate::{
    borders,
    codes::Codes,
    error::{Error, input},
    project::{Project, add_view_layer, has_table, json, parse},
    search::Control,
    spec::Spec,
    study::{Findings, Kept, Question, STATISTICS, Spread, Study, count_zonings, study},
};
use rusqlite::{Connection, Row, Transaction, params, params_from_iter, types::Value as Cell};
use std::{collections::BTreeMap, fs, path::Path, time::Instant};

/// `kept` says why a zoning is there: `best` (with rank 1 the best of all, and so
/// on), `random`, or `lowest` or `highest` followed by the name of a statistic.
/// `series` is the id of the first of the studies made together, for several numbers of zones.
const TABLES: &str = "CREATE TABLE IF NOT EXISTS zds_study (
  id INTEGER PRIMARY KEY, scenario_id INTEGER NOT NULL REFERENCES zds_scenario(id), settings TEXT NOT NULL,
  contiguity_id INTEGER NOT NULL REFERENCES zds_contiguity(id), question TEXT NOT NULL, zonings TEXT,
  studied INTEGER NOT NULL, complete INTEGER NOT NULL, proven INTEGER NOT NULL, best REAL NOT NULL,
  search REAL NOT NULL, better_than_search INTEGER NOT NULL, app_version TEXT NOT NULL, seconds REAL NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), series INTEGER);
CREATE TABLE IF NOT EXISTS zds_study_spread (
  study_id INTEGER NOT NULL REFERENCES zds_study(id), position INTEGER NOT NULL, statistic TEXT NOT NULL,
  defined INTEGER NOT NULL, least REAL NOT NULL, most REAL NOT NULL, mean REAL NOT NULL, deviation REAL NOT NULL,
  percentile_5 REAL NOT NULL, percentile_25 REAL NOT NULL, median REAL NOT NULL, percentile_75 REAL NOT NULL,
  percentile_95 REAL NOT NULL, areas REAL, bins TEXT NOT NULL, PRIMARY KEY (study_id, position)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS zds_study_zoning (
  study_id INTEGER NOT NULL REFERENCES zds_study(id), kept TEXT NOT NULL, rank INTEGER NOT NULL, code TEXT NOT NULL,
  score REAL, border_length REAL, pearson REAL, spearman REAL, slope REAL, r_squared REAL,
  pearson_weighted REAL, slope_weighted REAL, between_share_x REAL,
  between_share_y REAL, intraclass_x REAL, intraclass_y REAL, size_variation REAL, combined REAL,
  PRIMARY KEY (study_id, kept, rank)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS zds_study_zone (
  study_id INTEGER NOT NULL, kept TEXT NOT NULL, rank INTEGER NOT NULL, area INTEGER NOT NULL, zone INTEGER NOT NULL,
  PRIMARY KEY (study_id, kept, rank, area),
  FOREIGN KEY (study_id, kept, rank) REFERENCES zds_study_zoning(study_id, kept, rank)) WITHOUT ROWID;";

/// A study as stored, without its zonings.
#[derive(Debug, Clone, serde::Serialize)]
pub struct StudySummary {
    pub id: i64,
    /// The first of the studies made together with this one, if there were several.
    pub series: Option<i64>,
    pub scenario: String,
    pub created_at: String,
    pub spec: Spec,
    pub question: Question,
    pub findings: Findings,
    /// Statistics of the best zoning, by name.
    pub best: BTreeMap<String, f64>,
    /// Whether other zonings than the best are there. A lite copy may lack them.
    pub others: bool,
    pub seconds: f64,
}

impl Project {
    /// How many zonings a map has with these settings, if that can be counted.
    pub fn count_zonings(&mut self, spec: &Spec, control: &Control) -> Result<Option<u128>, Error> {
        let layer = self.layer()?;
        let (graph, _) = self.graph(&spec.contiguity, &layer)?;
        count_zonings(&graph, spec, control)
    }

    /// Studies all zonings that a saved scenario can have, and stores what was
    /// found. Returns the study's id. A cancelled study stores nothing.
    pub fn study(&mut self, scenario: &str, question: &Question, control: &Control) -> Result<i64, Error> {
        Ok(self.study_scales(scenario, None, question, control)?[0])
    }

    /// As [`Self::study`], for each number of zones from the scenario's own up to
    /// `most`. The studies are stored together, as one series, or not at all.
    pub fn study_scales(&mut self, scenario: &str, most: Option<usize>, question: &Question, control: &Control) -> Result<Vec<i64>, Error> {
        let (scenario_id, settings) = self.scenario(scenario)?;
        let first = Spec { graphics_card: None, ..parse(&settings)? };
        let numbers = first.zones..=most.unwrap_or(first.zones);
        if numbers.is_empty() {
            return input("the largest number of zones cannot be below the first");
        }
        let layer = self.layer_for(&first)?;
        let (contiguity_id, graph) = self.contiguity(&first.contiguity, &layer)?;
        let parts = numbers.clone().count();
        let mut done = Vec::with_capacity(parts);
        for (part, zones) in numbers.enumerate() {
            control.part(part, parts);
            let spec = Spec { zones, ..first.clone() };
            let clock = Instant::now();
            let study = study(&layer, &graph, &spec, question, control).map_err(|e| match e {
                Error::Input(why) if parts > 1 => Error::Input(format!("{zones} zones: {why}")),
                e => e,
            })?;
            done.push((spec, study, clock.elapsed().as_secs_f64()));
        }

        let codes = Codes::new(&layer.ids);
        let tx = self.db.transaction()?;
        tx.execute_batch(TABLES)?;
        // Columns that version 0.8.0 did not have.
        for (table, column, kind) in [
            ("zds_study", "series", "INTEGER"), ("zds_study_zoning", "pearson_weighted", "REAL"),
            ("zds_study_zoning", "slope_weighted", "REAL"),
        ] {
            if !has_column(&tx, table, column)? {
                tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
            }
        }
        let mut ids: Vec<i64> = Vec::with_capacity(parts);
        for (spec, study, seconds) in &done {
            let id = store(&tx, (scenario_id, contiguity_id), spec, question, study, *seconds, &codes)?;
            if let Some(certainty) = &study.certainty {
                borders::store(&tx, id, &graph, certainty)?;
            }
            ids.push(id);
            if parts > 1 {
                tx.execute("UPDATE zds_study SET series = ?1 WHERE id = ?2", [ids[0], id])?;
            }
        }
        tx.commit()?;
        Ok(ids)
    }

    /// Every study, oldest first.
    pub fn studies(&self) -> Result<Vec<StudySummary>, Error> {
        if !has_table(&self.db, "zds_study")? {
            return Ok(vec![]);
        }
        let series = if has_column(&self.db, "zds_study", "series")? { "s.series" } else { "NULL" };
        let mut query = self.db.prepare(&format!(
            "SELECT s.id, c.name, s.created_at, s.settings, s.question, s.zonings, s.studied, s.complete, s.proven, s.best,
                    s.search, s.better_than_search, s.seconds, {series}
             FROM zds_study s JOIN zds_scenario c ON c.id = s.scenario_id ORDER BY s.id"
        ))?;
        let mut spreads = self.db.prepare(
            "SELECT statistic, defined, least, most, mean, deviation, percentile_5, percentile_25, median, percentile_75,
                    percentile_95, areas, bins FROM zds_study_spread WHERE study_id = ?1 ORDER BY position",
        )?;
        let names = statistics(&self.db)?;
        let mut best = self
            .db
            .prepare(&format!("SELECT {names} FROM zds_study_zoning WHERE study_id = ?1 AND kept = 'best' AND rank = 1"))?;
        let mut others = self.db.prepare("SELECT EXISTS (SELECT 1 FROM zds_study_zoning WHERE study_id = ?1 AND kept <> 'best')")?;
        let mut rows = query.query([])?;
        let mut found = Vec::new();
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            let mut list = Vec::new();
            let mut each = spreads.query([id])?;
            while let Some(s) = each.next()? {
                list.push(spread(s)?);
            }
            let best = best.query_row([id], |r| {
                let mut values = BTreeMap::new();
                for (i, name) in STATISTICS.iter().enumerate() {
                    r.get::<_, Option<f64>>(i)?.map(|v| values.insert((*name).to_owned(), v));
                }
                Ok(values)
            })?;
            found.push(StudySummary {
                id,
                series: r.get(13)?,
                scenario: r.get(1)?,
                created_at: r.get(2)?,
                spec: parse(&r.get::<_, String>(3)?)?,
                question: parse(&r.get::<_, String>(4)?)?,
                findings: Findings {
                    count: r.get(5)?,
                    studied: r.get::<_, i64>(6)? as u64,
                    complete: r.get(7)?,
                    proven: r.get(8)?,
                    best: r.get(9)?,
                    search: r.get(10)?,
                    better_than_search: r.get::<_, i64>(11)? as u64,
                    spreads: list,
                },
                best,
                others: others.query_row([id], |r| r.get(0))?,
                seconds: r.get(12)?,
            });
        }
        Ok(found)
    }

    /// Zone of each area, from 0, in one of a study's zonings.
    pub fn study_zoning(&self, study: i64, kept: &str, rank: i64) -> Result<Vec<u32>, Error> {
        let none = || input(format!("there is no zoning {kept} {rank} in study {study}"));
        if !has_table(&self.db, "zds_study")? {
            return none();
        }
        let mut query = self
            .db
            .prepare("SELECT zone - 1 FROM zds_study_zone WHERE study_id = ?1 AND kept = ?2 AND rank = ?3 ORDER BY area")?;
        let zone_of: Vec<u32> = query.query_map(params![study, kept, rank], |r| r.get(0))?.collect::<Result<_, _>>()?;
        if zone_of.is_empty() { none() } else { Ok(zone_of) }
    }

    /// Writes the statistics of every zoning that a study kept to a CSV file,
    /// with those of the other studies in its series.
    pub fn export_study(&self, study: i64, path: &Path) -> Result<(), Error> {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
            return input("the name of the file must end in .csv");
        }
        if !self.studies()?.iter().any(|s| s.id == study) {
            return input(format!("there is no study {study}"));
        }
        self.check_not_a_source(path)?;
        let columns = statistics(&self.db)?;
        let others = if has_column(&self.db, "zds_study", "series")? {
            "OR s.series = (SELECT series FROM zds_study WHERE id = ?1)"
        } else {
            ""
        };
        // Best first, then by name, so that the order of rows is always the same.
        let mut query = self.db.prepare(&format!(
            "SELECT kept, rank, code, json_extract(s.settings, '$.zones'), {columns}
             FROM zds_study_zoning JOIN zds_study s ON s.id = study_id
             WHERE study_id = ?1 {others} ORDER BY study_id, kept <> 'best', kept, rank"
        ))?;
        let mut text = format!("zones,kept,rank,code,{}\n", STATISTICS.join(","));
        let mut rows = query.query([study])?;
        while let Some(r) = rows.next()? {
            text += &format!("{},{},{},{}", r.get::<_, i64>(3)?, r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?);
            for s in 0..STATISTICS.len() {
                text += &r.get::<_, Option<f64>>(4 + s)?.map_or(",".into(), |v| format!(",{v}"));
            }
            text.push('\n');
        }
        Ok(fs::write(path, text)?)
    }
}

fn store(
    tx: &Transaction, (scenario_id, contiguity_id): (i64, i64), spec: &Spec, question: &Question, study: &Study, seconds: f64, codes: &Codes,
) -> Result<i64, Error> {
    let f = &study.findings;
    tx.execute(
        "INSERT INTO zds_study (scenario_id, settings, contiguity_id, question, zonings, studied, complete, proven, best,
         search, better_than_search, app_version, seconds) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            scenario_id, json(spec), contiguity_id, json(question), f.count, f.studied as i64, f.complete, f.proven, f.best,
            f.search, f.better_than_search as i64, env!("CARGO_PKG_VERSION"), seconds
        ],
    )?;
    let id = tx.last_insert_rowid();
    for (position, s) in (1i64..).zip(&f.spreads) {
        let [p5, p25, median, p75, p95] = s.percentiles;
        tx.execute(
            "INSERT INTO zds_study_spread VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                id, position, s.statistic, s.defined as i64, s.least, s.most, s.mean, s.deviation, p5, p25, median, p75, p95,
                s.areas, json(&s.bins)
            ],
        )?;
    }
    {
        let marks = vec!["?"; 4 + STATISTICS.len()].join(", ");
        let mut zoning = tx.prepare(&format!("INSERT INTO zds_study_zoning (study_id, kept, rank, code, {}) VALUES ({marks})", STATISTICS.join(", ")))?;
        let mut zone = tx.prepare("INSERT INTO zds_study_zone VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for z in &study.zonings {
            let (kept, rank) = (z.kept.to_string(), z.rank as i64);
            let code = format!("{:032x}", codes.zoning(&z.zone_of, spec.zones));
            let head = [Cell::Integer(id), Cell::Text(kept.clone()), Cell::Integer(rank), Cell::Text(code)];
            let cells = z.statistics.iter().map(|v| if v.is_nan() { Cell::Null } else { Cell::Real(*v) });
            zoning.execute(params_from_iter(head.into_iter().chain(cells)))?;
            for (area, own) in (1i64..).zip(&z.zone_of) {
                zone.execute(params![id, kept, rank, area, own + 1])?;
            }
        }
    }
    // The best and the extremes can be drawn in GIS programs as they are.
    for z in study.zonings.iter().filter(|z| z.rank == 1 && z.kept != Kept::Random) {
        let kept = z.kept.to_string();
        add_view_layer(
            tx,
            &format!("zones_study_{id}_{}", kept.replace(' ', "_")),
            &format!("Study {id} of all zonings: {}", kept.replace('_', " ")),
            &format!("zds_study_zone z ON z.area = a.fid AND z.study_id = {id} AND z.kept = '{kept}' AND z.rank = 1"),
        )?;
    }
    Ok(id)
}

fn has_column(db: &Connection, table: &str, column: &str) -> Result<bool, Error> {
    Ok(db.query_row("SELECT count(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2", [table, column], |r| r.get(0))?)
}

/// Columns of the statistics, empty for any that the project does not have
/// because an earlier version made its studies.
fn statistics(db: &Connection) -> Result<String, Error> {
    let mut columns = Vec::new();
    for name in STATISTICS {
        columns.push(if has_column(db, "zds_study_zoning", name)? { name.to_owned() } else { format!("NULL AS {name}") });
    }
    Ok(columns.join(", "))
}

fn spread(r: &Row) -> Result<Spread, Error> {
    Ok(Spread {
        statistic: r.get(0)?,
        defined: r.get::<_, i64>(1)? as u64,
        least: r.get(2)?,
        most: r.get(3)?,
        mean: r.get(4)?,
        deviation: r.get(5)?,
        percentiles: [r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?],
        areas: r.get(11)?,
        bins: parse(&r.get::<_, String>(12)?)?,
    })
}
