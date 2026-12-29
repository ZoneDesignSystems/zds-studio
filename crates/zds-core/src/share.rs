//! Copies of a project to pass on: in full, or lite, without the source data.

use crate::{
    error::{Error, input},
    layer::Layer,
    project::{Project, has_table},
    spec::Spec,
    table::column,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::atomic::{AtomicU32, Ordering}};

/// Totals of the fields that one run used, for the zones of one of its results.
/// Only lite projects have this table, in place of the fields themselves.
const TOTALS_TABLE: &str = "CREATE TABLE IF NOT EXISTS zds_zone_total (
  run_id INTEGER NOT NULL, rank INTEGER NOT NULL, zone INTEGER NOT NULL, field TEXT NOT NULL, total REAL NOT NULL,
  PRIMARY KEY (run_id, rank, zone, field)) WITHOUT ROWID";

/// What a lite copy has.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Lite {
    /// Every zoning, and not only the best of each run and study. On a small map
    /// the values of areas can then be worked out from the many scores.
    pub every_zoning: bool,
    /// Run and rank of the one zoning whose zones get their totals. With totals
    /// of more than one, those of single areas could show as differences.
    pub totals: Option<(i64, i64)>,
}

/// What a project lacks because it is a lite copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LiteKind {
    BestZonings,
    EveryZoning,
}

/// A field whose totals are small in some zones.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SmallTotals {
    pub field: String,
    pub zones: usize,
}

/// Totals of a field for each zone, by name of the field.
pub type ZoneTotals = Vec<(String, Vec<f64>)>;

/// Number of this process, for names that no other one uses.
pub(crate) fn process() -> u32 {
    // Browsers have no processes, and only this engine uses their folder.
    if cfg!(target_family = "wasm") { 0 } else { std::process::id() }
}

fn temporary_folder() -> PathBuf {
    if cfg!(target_family = "wasm") { "/tmp".into() } else { std::env::temp_dir() }
}

/// A file that is deleted when no longer needed, also after an error.
struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        Self(temporary_folder().join(format!("zds-{}-{number}.gpkg", process())))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Writes a database to a new file without any free space, where deleted data could linger.
fn write_clean(db: &Connection, path: &Path) -> Result<(), Error> {
    // Under another name first, so that a failure leaves no half project.
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = Temporary(part.into());
    let _ = fs::remove_file(&part.0);
    db.execute("VACUUM INTO ?1", [part.0.to_string_lossy()])?;
    Ok(fs::rename(&part.0, path)?)
}

impl Project {
    /// Whether this is a lite copy, and of which kind.
    pub fn lite(&self) -> Result<Option<LiteKind>, Error> {
        let kind: Option<String> = self.db.query_row("SELECT value FROM zds_meta WHERE key = 'lite'", [], |r| r.get(0)).optional()?;
        Ok(kind.map(|k| if k == "every zoning" { LiteKind::EveryZoning } else { LiteKind::BestZonings }))
    }

    /// Refuses names that a copy cannot have. Projects are never replaced.
    pub fn check_copy(&self, path: &Path) -> Result<(), Error> {
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("gpkg")) {
            return input("a project file name must end in .gpkg");
        }
        self.check_not_a_source(path)
    }

    /// Copies the whole project, source data included.
    pub fn copy_full(&self, path: &Path) -> Result<(), Error> {
        self.check_copy(path)?;
        write_clean(&self.db, path)
    }

    /// Copies the project without its source data: the map and area codes, the
    /// settings, the migration flows and the results stay.
    pub fn copy_lite(&self, path: &Path, lite: &Lite) -> Result<(), Error> {
        self.check_copy(path)?;
        let totals = match lite.totals {
            Some((run, rank)) => self.zone_totals(run, rank)?,
            None => vec![],
        };
        let work = Temporary::new();
        let _ = fs::remove_file(&work.0);
        self.db.execute("VACUUM INTO ?1", [work.0.to_string_lossy()])?;
        let mut db = Connection::open(&work.0)?;
        // Views and triggers name the table that is about to be replaced.
        db.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
        let tx = db.transaction()?;
        keep_known_tables(&tx)?;
        drop_fields(&tx)?;
        drop_folders(&tx)?;
        if !lite.every_zoning {
            keep_best(&tx)?;
        }
        tx.execute_batch("DROP TABLE IF EXISTS zds_zone_total")?;
        if let Some((run, rank)) = lite.totals {
            tx.execute_batch(TOTALS_TABLE)?;
            let mut insert = tx.prepare("INSERT INTO zds_zone_total VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for (field, sums) in &totals {
                for (zone, total) in (1i64..).zip(sums) {
                    insert.execute(params![run, rank, zone, field, total])?;
                }
            }
        }
        let kind = if lite.every_zoning && self.lite()? != Some(LiteKind::BestZonings) { "every zoning" } else { "best zonings" };
        tx.execute("INSERT OR REPLACE INTO zds_meta VALUES ('lite', ?1)", [kind])?;
        tx.commit()?;
        write_clean(&db, path)
        // The connection closes before the working file is deleted.
    }

    /// Totals for the zones of a result, of the fields that its run used: from
    /// the fields, or as stored in a lite copy.
    pub fn zone_totals(&self, run: i64, rank: i64) -> Result<ZoneTotals, Error> {
        let spec = self.run_spec(run)?;
        let layer = self.layer()?;
        if !has_fields(&layer, &spec) {
            return self.stored_totals(run, rank, spec.zones)?.ok_or_else(|| Error::Input(format!("this project has no data for the zones of run {run}")));
        }
        let zoning = self.zoning(run, rank)?;
        let mut used = HashSet::new();
        let mut totals = Vec::new();
        for name in spec.criteria.iter().flat_map(|c| c.aim.fields()) {
            let name = &column(&layer.columns, name)?.name;
            if used.insert(name.clone()) {
                let mut sums = vec![0.0; spec.zones];
                layer.numbers(name)?.iter().zip(&zoning).for_each(|(v, (_, z))| sums[*z as usize - 1] += v);
                totals.push((name.clone(), sums));
            }
        }
        Ok(totals)
    }

    /// Totals kept in a lite copy, if it has any for this result.
    pub fn stored_totals(&self, run: i64, rank: i64, zones: usize) -> Result<Option<ZoneTotals>, Error> {
        if !has_table(&self.db, "zds_zone_total")? {
            return Ok(None);
        }
        let mut query = self.db.prepare("SELECT field, zone, total FROM zds_zone_total WHERE run_id = ?1 AND rank = ?2 ORDER BY field, zone")?;
        let mut rows = query.query([run, rank])?;
        let mut totals: ZoneTotals = Vec::new();
        while let Some(r) = rows.next()? {
            let (field, zone): (String, usize) = (r.get(0)?, r.get::<_, i64>(1)? as usize);
            if totals.last().is_none_or(|t| t.0 != field) {
                totals.push((field, vec![0.0; zones]));
            }
            if let Some(total) = totals.last_mut().expect("just added").1.get_mut(zone - 1) {
                *total = r.get(2)?;
            }
        }
        Ok(Some(totals).filter(|t| !t.is_empty()))
    }

    /// Zones of a result with only one area. Their totals are that area's own values.
    pub fn single_areas(&self, run: i64, rank: i64) -> Result<usize, Error> {
        let mut sizes = std::collections::HashMap::new();
        self.zoning(run, rank)?.iter().for_each(|(_, zone)| *sizes.entry(*zone).or_insert(0) += 1);
        Ok(sizes.values().filter(|&&n| n == 1).count())
    }

    /// Fields with totals above 0 but below `least` in some zones. Such small
    /// numbers can point to single people.
    pub fn small_totals(&self, run: i64, rank: i64, least: f64) -> Result<Vec<SmallTotals>, Error> {
        let small = |sums: &[f64]| sums.iter().filter(|&&s| s > 0.0 && s < least).count();
        let totals = self.zone_totals(run, rank)?.into_iter().map(|(field, sums)| SmallTotals { field, zones: small(&sums) });
        Ok(totals.filter(|t| t.zones > 0).collect())
    }
}

/// Whether the project has every field that the goals of a design need.
pub fn has_fields(layer: &Layer, spec: &Spec) -> bool {
    spec.criteria.iter().flat_map(|c| c.aim.fields()).all(|name| layer.columns.iter().any(|c| c.name.eq_ignore_ascii_case(name)))
}

/// Drops tables that other programs added, since they may hold anything.
fn keep_known_tables(db: &Connection) -> Result<(), Error> {
    let mut query = db.prepare("SELECT type, name FROM sqlite_master WHERE type IN ('table', 'view')")?;
    let all: Vec<(String, String)> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let own_view = |name: &str| name.starts_with("zones_run_") || name.starts_with("zones_study_");
    let known = |kind: &str, name: &str| {
        name == "areas" || ["zds_", "gpkg_", "sqlite_", "rtree_areas_geom"].iter().any(|p| name.starts_with(p)) || kind == "view" && own_view(name)
    };
    for (kind, name) in all.iter().filter(|(kind, name)| !known(kind, name)) {
        // Dropping one can take others with it, such as the parts of an index.
        db.execute_batch(&format!("DROP {kind} IF EXISTS \"{}\"", name.replace('"', "\"\"")))?;
        forget_layer(db, name)?;
    }
    Ok(())
}

fn forget_layer(db: &Connection, name: &str) -> Result<(), Error> {
    for table in ["gpkg_geometry_columns", "gpkg_extensions", "gpkg_ogr_contents", "gpkg_contents"] {
        if has_table(db, table)? {
            db.execute(&format!("DELETE FROM {table} WHERE table_name = ?1"), [name])?;
        }
    }
    Ok(())
}

/// Replaces the areas by a table with only their shapes and codes.
fn drop_fields(db: &Connection) -> Result<(), Error> {
    let mut query = db.prepare("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'areas'")?;
    let triggers: Vec<String> = query.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    db.execute_batch(
        "CREATE TABLE lite_areas (fid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, geom MULTIPOLYGON NOT NULL, area_id TEXT NOT NULL UNIQUE);
         INSERT INTO lite_areas SELECT fid, geom, area_id FROM areas ORDER BY fid;
         DROP TABLE areas;
         ALTER TABLE lite_areas RENAME TO areas;
         DELETE FROM zds_field;",
    )?;
    triggers.iter().try_for_each(|t| db.execute_batch(t))?;
    Ok(())
}

/// Keeps only the names of source files. Folders say things about the owner.
fn drop_folders(db: &Connection) -> Result<(), Error> {
    for table in ["zds_source", "zds_flow_set"] {
        if !has_table(db, table)? {
            continue;
        }
        let mut query = db.prepare(&format!("SELECT id, path FROM {table}"))?;
        let sources: Vec<(i64, String)> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        for (id, path) in sources {
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            db.execute(&format!("UPDATE {table} SET path = ?1 WHERE id = ?2"), params![name, id])?;
        }
    }
    Ok(())
}

/// Keeps the best zoning of each run and study, and drops the others with their scores.
fn keep_best(db: &Connection) -> Result<(), Error> {
    for table in ["zds_zoning", "zds_criterion_score", "zds_zoning_code", "zds_solution"] {
        if has_table(db, table)? {
            db.execute(&format!("DELETE FROM {table} WHERE rank > 1"), [])?;
        }
    }
    for table in ["zds_study_zone", "zds_study_zoning"] {
        if has_table(db, table)? {
            db.execute(&format!("DELETE FROM {table} WHERE rank > 1 OR kept <> 'best'"), [])?;
        }
    }
    // The zonings can be made again, so with the mean densities of many of them
    // the people of each area could be worked out.
    for (table, which) in [("zds_scale_value", ""), ("zds_scale_summary", " WHERE indicator = 'G_MeanPopD'"), ("zds_scale_indicator", " WHERE indicator = 'G_MeanPopD'")] {
        if has_table(db, table)? {
            db.execute(&format!("DELETE FROM {table}{which}"), [])?;
        }
    }
    let mut query = db.prepare("SELECT name FROM sqlite_master WHERE type = 'view'")?;
    let views: Vec<String> = query.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let best = |name: &str| if name.starts_with("zones_study_") { name.ends_with("_best") } else { !name.contains("_rank_") };
    for name in views.iter().filter(|name| !best(name)) {
        db.execute_batch(&format!("DROP VIEW \"{name}\""))?;
        forget_layer(db, name)?;
    }
    Ok(())
}
