//! Project files: one GeoPackage (a SQLite database) holding the map, joined
//! data, settings and every result. GIS programs can open its map layers.

use crate::{
    codes::{Codes, repeats},
    contiguity::Rule,
    crs::Crs,
    dissolve::dissolve,
    error::{Error, input},
    geometry::{bounds, from_gpkg, to_gpkg},
    export::Table,
    geopackage::{self, CUSTOM_SRS},
    gpu::graphics_card,
    graph::Graph,
    explore::{Curve, Evidence, Point, Range, Suggestion, explore, suggest},
    layer::{Layer, Only, ReadOptions, fingerprint, is_map},
    search::{Control, design_with},
    share::has_fields,
    spec::{ContiguitySpec, LinkEdits, Links, Spec},
    table::{Column, Value, column, join, read_table},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params, params_from_iter, types::{Value as Cell, ValueRef}};
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, time::Instant};

/// Added by the first run with several balanced criteria: the least that each
/// reached by itself, as a share of what random zonings score.
const ALONE_TABLE: &str = "CREATE TABLE IF NOT EXISTS zds_criterion_alone (
  run_id INTEGER NOT NULL REFERENCES zds_run(id), criterion INTEGER NOT NULL, relative_to_random REAL NOT NULL,
  PRIMARY KEY (run_id, criterion)) WITHOUT ROWID;";

const FORMAT: i64 = 1;
/// Added to projects by their first run with criteria, so that projects made by
/// earlier versions still open.
const CRITERION_TABLE: &str = "CREATE TABLE IF NOT EXISTS zds_criterion_score (
  run_id INTEGER NOT NULL, rank INTEGER NOT NULL, criterion INTEGER NOT NULL,
  score REAL NOT NULL, relative_to_random REAL NOT NULL, PRIMARY KEY (run_id, rank, criterion),
  FOREIGN KEY (run_id, rank) REFERENCES zds_solution(run_id, rank)) WITHOUT ROWID";
/// As above, by the first run with codes. Equal codes mean equal zones, also in
/// different runs; they are written as 32 hexadecimal digits.
const CODE_TABLE: &str = "CREATE TABLE IF NOT EXISTS zds_zoning_code (
  run_id INTEGER NOT NULL, rank INTEGER NOT NULL, code TEXT NOT NULL, PRIMARY KEY (run_id, rank),
  FOREIGN KEY (run_id, rank) REFERENCES zds_solution(run_id, rank)) WITHOUT ROWID";
/// As above, added when a range of zone numbers is first tried.
const EXPLORATION_TABLES: &str = "CREATE TABLE IF NOT EXISTS zds_exploration (
  id INTEGER PRIMARY KEY, scenario_id INTEGER NOT NULL REFERENCES zds_scenario(id), settings TEXT NOT NULL,
  zone_range TEXT NOT NULL, lucky_shuffles INTEGER, app_version TEXT NOT NULL, seconds REAL NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE IF NOT EXISTS zds_exploration_point (
  exploration_id INTEGER NOT NULL REFERENCES zds_exploration(id), zones INTEGER NOT NULL, score REAL NOT NULL,
  relative_to_random TEXT NOT NULL, border_length REAL NOT NULL, bic REAL, aic REAL,
  PRIMARY KEY (exploration_id, zones)) WITHOUT ROWID;";
const RESERVED: [&str; 3] = ["fid", "geom", "area_id"];

pub struct Project {
    pub(crate) db: Connection,
    path: PathBuf,
}

/// Which attributes to copy into the project.
#[derive(Debug, Clone)]
pub enum Fields {
    All,
    Named(Vec<String>),
}

/// What to export from a zoning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Content {
    /// Every area, with its zone number.
    Areas,
    /// The zones, each merged into one shape, with their totals of the fields
    /// that the run used.
    Zones,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceState {
    Unchanged,
    Changed,
    Missing,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Source {
    pub kind: String,
    pub path: PathBuf,
    pub fields: Vec<String>,
    /// Field whose values were matched to area ids.
    pub key: Option<String>,
    /// How the original file compares with the copy taken at import.
    pub state: SourceState,
}

/// Scores for a range of zone numbers.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Exploration {
    pub id: i64,
    pub scenario: String,
    /// Settings used, except that `zones` was varied.
    pub spec: Spec,
    pub range: Range,
    pub curve: Curve,
    pub suggested: Option<Suggestion>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RunSummary {
    pub id: i64,
    pub scenario: String,
    pub created_at: String,
    pub spec: Spec,
    pub solutions: usize,
    pub best_score: f64,
    pub best_border: f64,
    pub worst_score: f64,
    pub unconverged: usize,
    /// Absent for runs made before zonings had codes.
    pub variety: Option<Variety>,
    pub seconds: f64,
}

/// How far the starts of a run agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Variety {
    /// Different zonings among the results.
    pub different: usize,
    /// Starts that led to the best zoning.
    pub best: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Solution {
    pub rank: i64,
    pub score: f64,
    pub border_length: f64,
    pub converged: bool,
    /// Rank of a better or equal result with the very same zones.
    pub same_as: Option<i64>,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct JoinSummary {
    pub unmatched_units: usize,
    pub unmatched_rows: usize,
}

impl Project {
    /// Creates a project from a map. An existing file is never replaced.
    pub fn create(path: &Path, map: &Path, options: &ReadOptions, fields: &Fields) -> Result<Self, Error> {
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("gpkg")) {
            return input("a project file name must end in .gpkg");
        }
        let layer = Layer::read(map, options)?;
        let chosen = choose(&layer.columns, fields)?;
        let hash = fingerprint(map)?;
        // Claims the name, failing if the file already exists.
        fs::File::create_new(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Error::Input("that file already exists; choose another name".into()),
            _ => e.into(),
        })?;
        let built = (|| {
            let mut db = geopackage::create(path)?;
            let tx = db.transaction()?;
            tx.execute_batch(include_str!("project.sql"))?;
            tx.execute("INSERT INTO zds_meta VALUES ('format', ?1), ('created_with', ?2)", params![FORMAT.to_string(), env!("CARGO_PKG_VERSION")])?;
            if let Some(encoding) = &options.encoding {
                tx.execute("INSERT INTO zds_meta VALUES ('map_encoding', ?1)", [encoding])?;
            }
            if let Some(only) = &options.only {
                tx.execute("INSERT INTO zds_meta VALUES ('map_only', ?1)", [json(only)])?;
            }
            write_map(&tx, &layer)?;
            add_columns(&tx, "map", map, &hash, options.id_field.as_deref(), &chosen)?;
            tx.commit()?;
            Ok(Self { db, path: path.to_owned() })
        })();
        if built.is_err() {
            let _ = fs::remove_file(path);
        }
        built
    }

    pub fn open(path: &Path) -> Result<Self, Error> {
        if !path.is_file() {
            return input(format!("there is no file {}", path.display()));
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.execute_batch("PRAGMA foreign_keys = ON")?;
        let format: Option<String> = db
            .query_row("SELECT value FROM zds_meta WHERE key = 'format'", [], |r| r.get(0))
            .map_err(|_| Error::Input("this file is not a ZDS Studio project".into()))
            .map(Some)?;
        match format.and_then(|f| f.parse::<i64>().ok()) {
            Some(FORMAT) => Ok(Self { db, path: path.to_owned() }),
            _ => input("this project was made by a different version of ZDS Studio"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds chosen fields from a CSV or Excel table or another map file. Rows are matched
    /// by comparing `key` to area ids; the file the project was made from needs
    /// no key while it is unchanged, because its rows are already in order.
    /// Existing fields are never replaced, so earlier results stay valid.
    pub fn add_fields(
        &mut self,
        file: &Path,
        key: Option<&str>,
        encoding: Option<&str>,
        fields: &Fields,
    ) -> Result<JoinSummary, Error> {
        self.add_sheet(file, None, key, encoding, fields)
    }

    /// As [`Self::add_fields`], from the named sheet of an Excel workbook.
    pub fn add_sheet(
        &mut self,
        file: &Path,
        sheet: Option<&str>,
        key: Option<&str>,
        encoding: Option<&str>,
        fields: &Fields,
    ) -> Result<JoinSummary, Error> {
        let is_csv = !is_map(file);
        let hash = fingerprint(file)?;
        let original: String = self.db.query_row("SELECT sha256 FROM zds_source ORDER BY id LIMIT 1", [], |r| r.get(0))?;
        let table = if is_csv {
            read_table(file, sheet)?
        } else {
            let encoding = encoding.map(str::to_owned).or(self.map_encoding()?);
            // The same units again, or the rows would not be in the same order.
            let only = if hash == original { self.map_only()? } else { None };
            Layer::read(file, &ReadOptions { encoding, only, ..Default::default() })?.columns
        };
        let chosen = choose(&table, fields)?;
        let (key, columns, summary) = if hash == original {
            let columns = chosen.into_iter().cloned().collect();
            (None, columns, JoinSummary { unmatched_units: 0, unmatched_rows: 0 })
        } else {
            let Some(key) = key else { return input("choose the field that holds the area codes") };
            let key = column(&table, key)?.name.clone();
            let mut names: Vec<String> = chosen.into_iter().map(|c| c.name.clone()).collect();
            if matches!(fields, Fields::All) {
                names.retain(|n| *n != key);
            }
            let joined = join(&table, &key, &names, &self.ids()?)?;
            let summary = JoinSummary { unmatched_units: joined.unmatched_units, unmatched_rows: joined.unmatched_rows };
            (Some(key), joined.columns, summary)
        };
        let tx = self.db.transaction()?;
        // Any table counts as "csv", so that earlier versions can open the project.
        let kind = if is_csv { "csv" } else { "map" };
        add_columns(&tx, kind, file, &hash, key.as_deref(), &columns.iter().collect::<Vec<_>>())?;
        tx.commit()?;
        Ok(summary)
    }

    /// What each field is needed for, such as "run 3". Fields that nothing needs are left out.
    pub fn field_uses(&self) -> Result<Vec<(String, String)>, Error> {
        let mut needed: Vec<(String, String)> = Vec::new();
        let mut spec = |spec: &Spec, what: String| needed.extend(spec.criteria.iter().flat_map(|c| c.aim.fields()).map(|f| (f.to_owned(), what.clone())));
        for r in self.runs()? {
            spec(&r.spec, format!("run {}", r.id));
        }
        for e in self.explorations()? {
            spec(&e.spec, format!("curve {}", e.id));
        }
        let studies = self.studies()?;
        for s in &studies {
            spec(&s.spec, format!("study {}", s.id));
        }
        for s in studies {
            let asked = [s.question.x, s.question.y].into_iter().flatten().flat_map(|v| std::iter::once(v.field).chain(v.per)).chain(s.question.size);
            needed.extend(asked.map(|f| (f, format!("study {}", s.id))));
        }
        needed.extend(self.flow_sets()?.into_iter().filter_map(|f| Some((f.options.population?, format!("the rates of the flows {}", f.name)))));
        needed.extend(self.scales()?.into_iter().filter_map(|s| Some((s.spec.population?, format!("comparison {}", s.id)))));
        Ok(self.field_names()?.into_iter().filter_map(|name| {
            let mut uses: Vec<String> = Vec::new();
            for (_, what) in needed.iter().filter(|(f, _)| f.eq_ignore_ascii_case(&name)) {
                if !uses.contains(what) {
                    uses.push(what.clone());
                }
            }
            (!uses.is_empty()).then(|| (name, uses.join(", ")))
        }).collect())
    }

    /// Takes fields out of the project, all or none. Those that a result or
    /// rates need are refused. The files they came from are not touched.
    pub fn remove_fields(&mut self, names: &[String]) -> Result<(), Error> {
        let held = self.field_names()?;
        let mut going: Vec<&String> = Vec::new();
        for name in names {
            let Some(found) = held.iter().find(|h| h.eq_ignore_ascii_case(name)) else { return input(format!("the project has no field called {name}")) };
            if !going.contains(&found) {
                going.push(found);
            }
        }
        if let Some((name, uses)) = self.field_uses()?.into_iter().find(|(n, _)| going.contains(&n)) {
            return input(format!("{name} is needed for {uses}, so it stays in the project"));
        }
        let tx = self.db.transaction()?;
        // The index of shapes has triggers with functions that SQLite itself
        // does not know, so they are set aside while the table changes.
        let triggers: Vec<(String, String)> = {
            let mut query = tx.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'areas'")?;
            query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        for (name, _) in &triggers {
            tx.execute_batch(&format!("DROP TRIGGER {}", quote(name)))?;
        }
        for name in going {
            tx.execute_batch(&format!("ALTER TABLE areas DROP COLUMN {}", quote(name)))?;
            tx.execute("DELETE FROM zds_field WHERE name = ?1", [name])?;
        }
        for (_, sql) in &triggers {
            tx.execute_batch(sql)?;
        }
        // The first source is the map, which gave the shapes.
        tx.execute("DELETE FROM zds_source WHERE id > (SELECT min(id) FROM zds_source) AND id NOT IN (SELECT source_id FROM zds_field)", [])?;
        Ok(tx.commit()?)
    }

    /// The text encoding given when the project was made, if any.
    pub fn map_encoding(&self) -> Result<Option<String>, Error> {
        Ok(self.db.query_row("SELECT value FROM zds_meta WHERE key = 'map_encoding'", [], |r| r.get(0)).optional()?)
    }

    /// The part of the map file that the project was made from, if not all of it.
    pub fn map_only(&self) -> Result<Option<Only>, Error> {
        let found: Option<String> = self.db.query_row("SELECT value FROM zds_meta WHERE key = 'map_only'", [], |r| r.get(0)).optional()?;
        found.map(|text| parse(&text)).transpose()
    }

    fn ids(&self) -> Result<Vec<String>, Error> {
        let mut query = self.db.prepare("SELECT area_id FROM areas ORDER BY fid")?;
        let ids = query.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(ids)
    }

    /// Names of the attributes held in the project.
    pub fn field_names(&self) -> Result<Vec<String>, Error> {
        let mut query = self.db.prepare("SELECT name FROM zds_field ORDER BY rowid")?;
        let names = query.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(names)
    }

    /// The map and all its attributes.
    pub fn layer(&self) -> Result<Layer, Error> {
        let names = self.field_names()?;
        let list: String = names.iter().map(|n| format!(", {}", quote(n))).collect();
        let mut columns: Vec<Column> = names.into_iter().map(|name| Column { name, values: Vec::new() }).collect();
        let (mut ids, mut shapes) = (Vec::new(), Vec::new());
        let mut query = self.db.prepare(&format!("SELECT area_id, geom{list} FROM areas ORDER BY fid"))?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            ids.push(row.get(0)?);
            shapes.push(from_gpkg(row.get_ref(1)?.as_blob().map_err(|_| Error::Input("an area has no shape".into()))?)?);
            for (i, column) in columns.iter_mut().enumerate() {
                column.values.push(match row.get_ref(i + 2)? {
                    ValueRef::Integer(v) => Value::Integer(v),
                    ValueRef::Real(v) => Value::Number(v),
                    ValueRef::Text(v) => Value::Text(String::from_utf8_lossy(v).into_owned()),
                    ValueRef::Null | ValueRef::Blob(_) => Value::Missing,
                });
            }
        }
        Ok(Layer { ids, shapes, columns, crs: self.crs()?, flows: vec![] })
    }

    pub fn crs(&self) -> Result<Option<Crs>, Error> {
        let found = self.db.query_row(
            "SELECT s.srs_id, s.definition FROM gpkg_contents c JOIN gpkg_spatial_ref_sys s USING (srs_id) WHERE c.table_name = 'areas'",
            [],
            |r| Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?)),
        )?;
        Ok(match found {
            (-1, _) => None,
            // Later versions may know a system that an earlier one did not.
            (CUSTOM_SRS, wkt) => Some(Crs::from_wkt(&wkt)),
            (code, wkt) => Some(Crs { epsg: Some(code), wkt }),
        })
    }

    /// The contiguity graph for these settings, built once and then reused.
    pub fn contiguity(&mut self, spec: &ContiguitySpec, layer: &Layer) -> Result<(i64, Graph), Error> {
        if let Some((id, graph, _)) = self.stored_graph(spec, layer)? {
            return Ok((id, graph));
        }
        let (graph, links) = spec.build(layer)?;
        let links: HashSet<(u32, u32)> = links.into_iter().collect();
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO zds_contiguity (settings) VALUES (?1)", [json(spec)])?;
        let id = tx.last_insert_rowid();
        {
            let mut insert = tx.prepare("INSERT INTO zds_contiguity_edge VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for (a, b, border) in graph.edges() {
                insert.execute(params![id, a + 1, b + 1, border, links.contains(&(a, b))])?;
            }
        }
        tx.commit()?;
        Ok((id, graph))
    }

    fn stored_graph(&self, spec: &ContiguitySpec, layer: &Layer) -> Result<Option<(i64, Graph, Links)>, Error> {
        let known: Option<i64> =
            self.db.query_row("SELECT id FROM zds_contiguity WHERE settings = ?1", [json(spec)], |r| r.get(0)).optional()?;
        let Some(id) = known else { return Ok(None) };
        let mut query = self.db.prepare("SELECT area_a, area_b, border_length, is_link FROM zds_contiguity_edge WHERE contiguity_id = ?1")?;
        let mut rows = query.query([id])?;
        let (mut edges, mut links) = (Vec::new(), Links::new());
        while let Some(r) = rows.next()? {
            let (a, b) = (r.get::<_, u32>(0)? - 1, r.get::<_, u32>(1)? - 1);
            edges.push((a, b, r.get(2)?));
            if r.get(3)? {
                links.push((a, b));
            }
        }
        Ok(Some((id, Graph::from_edges(layer.len(), edges), links)))
    }

    /// As [`Self::contiguity`], with the links that are not borders, for looking
    /// at. Links edited by hand are not stored until a design uses them, or
    /// every click would add a whole graph to the project.
    pub fn graph(&mut self, spec: &ContiguitySpec, layer: &Layer) -> Result<(Graph, Links), Error> {
        if spec.edits.is_empty() {
            self.contiguity(spec, layer)?;
        }
        if let Some((_, graph, links)) = self.stored_graph(spec, layer)? {
            return Ok((graph, links));
        }
        let borders = ContiguitySpec { link_islands: false, edits: LinkEdits::default(), ..spec.clone() };
        let (_, graph) = self.contiguity(&borders, layer)?;
        spec.link(graph, layer)
    }

    /// Creates a scenario, or updates the settings of an existing one.
    pub fn save_scenario(&mut self, name: &str, spec: &Spec) -> Result<(), Error> {
        if name.trim().is_empty() {
            return input("a scenario needs a name");
        }
        self.db.execute(
            "INSERT INTO zds_scenario (name, settings) VALUES (?1, ?2) ON CONFLICT (name) DO UPDATE
             SET settings = excluded.settings, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            [name, &json(spec)],
        )?;
        Ok(())
    }

    /// Saved scenarios and their settings, by name.
    pub fn scenarios(&self) -> Result<Vec<(String, Spec)>, Error> {
        let mut query = self.db.prepare("SELECT name, settings FROM zds_scenario ORDER BY name")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
        rows.map(|row| row.map_err(Error::from).and_then(|(name, s)| Ok((name, parse(&s)?)))).collect()
    }

    /// Runs a saved scenario and stores every zoning found. Returns the run id.
    pub fn run(&mut self, scenario: &str) -> Result<i64, Error> {
        self.run_with(scenario, &Control::default())
    }

    /// As [`Project::run`], with progress and cancelling. A cancelled run
    /// stores nothing.
    pub fn run_with(&mut self, scenario: &str, control: &Control) -> Result<i64, Error> {
        let (scenario_id, settings, spec) = self.ready(scenario)?;
        let layer = self.layer_for(&spec)?;
        let objective = spec.objective(&layer)?;
        let (contiguity_id, graph) = self.contiguity(&spec.contiguity, &layer)?;
        let clock = Instant::now();
        let settings_used = spec.settings();
        control.plan(settings_used.work());
        let outcomes = design_with(&graph, &objective, &settings_used, control)?;
        let seconds = clock.elapsed().as_secs_f64();
        outcomes[0].partition.check(&graph)?;

        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO zds_run (scenario_id, settings, contiguity_id, app_version, seconds) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![scenario_id, settings, contiguity_id, env!("CARGO_PKG_VERSION"), seconds],
        )?;
        let run = tx.last_insert_rowid();
        tx.execute_batch(CRITERION_TABLE)?;
        tx.execute_batch(CODE_TABLE)?;
        if !outcomes[0].alone.is_empty() {
            tx.execute_batch(ALONE_TABLE)?;
            for (i, alone) in (1i64..).zip(&outcomes[0].alone) {
                tx.execute("INSERT INTO zds_criterion_alone VALUES (?1, ?2, ?3)", params![run, i, alone])?;
            }
        }
        let codes = Codes::new(&layer.ids);
        {
            let mut criterion = tx.prepare("INSERT INTO zds_criterion_score VALUES (?1, ?2, ?3, ?4, ?5)")?;
            let mut solution = tx.prepare("INSERT INTO zds_solution VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
            let mut code = tx.prepare("INSERT INTO zds_zoning_code VALUES (?1, ?2, ?3)")?;
            let mut zoning = tx.prepare("INSERT INTO zds_zoning VALUES (?1, ?2, ?3, ?4)")?;
            for (rank, o) in (1i64..).zip(&outcomes) {
                solution.execute(params![run, rank, o.run as i64, o.score, o.cut, o.combined, o.moves as i64, o.converged])?;
                for (i, (score, relative)) in (1i64..).zip(o.scores.iter().zip(&o.relative)) {
                    criterion.execute(params![run, rank, i, score, relative])?;
                }
                let own = codes.zoning(o.partition.zone_of(), o.partition.zones());
                code.execute(params![run, rank, format!("{own:032x}")])?;
                for (area, zone) in (1i64..).zip(o.partition.zone_of()) {
                    zoning.execute(params![run, rank, area, zone + 1])?;
                }
            }
        }
        add_result_layers(&tx)?;
        // Projects made by earlier versions have none yet.
        geopackage::add_spatial_index(&tx, "areas", &layer.shapes)?;
        tx.commit()?;
        Ok(run)
    }

    /// Tries a range of zone numbers for a saved scenario and stores the scores,
    /// not the zonings: running the scenario with one of the numbers gives the
    /// same zoning again, or a better one with annealing. Returns the exploration's id.
    pub fn explore(&mut self, scenario: &str, range: &Range, control: &Control) -> Result<i64, Error> {
        let (scenario_id, settings) = self.scenario(scenario)?;
        // The graphics card is for the design only, so none is recorded here.
        let spec = Spec { graphics_card: None, ..parse(&settings)? };
        let settings = json(&spec);
        let layer = self.layer_for(&spec)?;
        let (_, graph) = self.contiguity(&spec.contiguity, &layer)?;
        let clock = Instant::now();
        let curve = explore(&layer, &graph, &spec, range, control)?;
        let seconds = clock.elapsed().as_secs_f64();
        let tx = self.db.transaction()?;
        tx.execute_batch(EXPLORATION_TABLES)?;
        tx.execute(
            "INSERT INTO zds_exploration (scenario_id, settings, zone_range, lucky_shuffles, app_version, seconds)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![scenario_id, settings, json(range), curve.lucky.map(|l| l as i64), env!("CARGO_PKG_VERSION"), seconds],
        )?;
        let id = tx.last_insert_rowid();
        for p in &curve.points {
            let e = p.evidence;
            tx.execute(
                "INSERT INTO zds_exploration_point VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, p.zones as i64, p.score, json(&p.relative), p.border_length, e.map(|e| e.bic), e.map(|e| e.aic)],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Every exploration, oldest first.
    pub fn explorations(&self) -> Result<Vec<Exploration>, Error> {
        if !self.has_table("zds_exploration")? {
            return Ok(vec![]);
        }
        let mut query = self.db.prepare(
            "SELECT e.id, c.name, e.settings, e.zone_range, e.lucky_shuffles FROM zds_exploration e
             JOIN zds_scenario c ON c.id = e.scenario_id ORDER BY e.id",
        )?;
        let mut points = self.db.prepare(
            "SELECT zones, score, relative_to_random, border_length, bic, aic FROM zds_exploration_point
             WHERE exploration_id = ?1 ORDER BY zones",
        )?;
        let mut rows = query.query([])?;
        let mut found = Vec::new();
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let range: Range = parse(&r.get::<_, String>(3)?)?;
            let mut list = Vec::new();
            let mut each = points.query([id])?;
            while let Some(p) = each.next()? {
                let evidence = match (p.get(4)?, p.get(5)?) {
                    (Some(bic), Some(aic)) => Some(Evidence { bic, aic }),
                    _ => None,
                };
                list.push(Point {
                    zones: p.get::<_, i64>(0)? as usize,
                    score: p.get(1)?,
                    relative: parse(&p.get::<_, String>(2)?)?,
                    border_length: p.get(3)?,
                    evidence,
                });
            }
            let suggested = suggest(&list, range.measure);
            let curve = Curve { points: list, lucky: r.get::<_, Option<i64>>(4)?.map(|l| l as usize) };
            found.push(Exploration { id, scenario: r.get(1)?, spec: parse(&r.get::<_, String>(2)?)?, range, curve, suggested });
        }
        Ok(found)
    }

    /// A scenario's id and settings, with the card that will really be used:
    /// the project may come from another computer.
    fn ready(&self, name: &str) -> Result<(i64, String, Spec), Error> {
        let (id, settings) = self.scenario(name)?;
        let mut spec: Spec = parse(&settings)?;
        if spec.graphics_card.is_some() {
            spec.graphics_card = graphics_card();
            if spec.graphics_card.is_none() {
                return input("this computer has no suitable graphics card; turn off \"Use graphics card\"");
            }
        }
        Ok((id, json(&spec), spec))
    }

    pub(crate) fn scenario(&self, name: &str) -> Result<(i64, String), Error> {
        let mut query = self.db.prepare("SELECT id, settings FROM zds_scenario WHERE name = ?1")?;
        let found = query.query_row([name], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        found.ok_or_else(|| Error::Input(format!("there is no scenario called {name}")))
    }

    fn has_table(&self, name: &str) -> Result<bool, Error> {
        has_table(&self.db, name)
    }

    /// Refuses a path that is a project, or a file that this one was made from.
    pub(crate) fn check_not_a_source(&self, path: &Path) -> Result<(), Error> {
        if is_project(path) {
            return input("that file is a ZDS Studio project; choose another name");
        }
        let same = |a: &Path| matches!((a.canonicalize(), path.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if self.sources()?.iter().any(|s| same(&s.path)) || self.flow_sets()?.iter().any(|s| same(Path::new(&s.path))) {
            return input("this project's data came from that file; choose another name");
        }
        Ok(())
    }

    pub fn runs(&self) -> Result<Vec<RunSummary>, Error> {
        let variety = self.variety()?;
        let mut query = self.db.prepare(
            "SELECT r.id, c.name, r.created_at, r.settings, count(*), min(CASE s.rank WHEN 1 THEN s.score END),
                    min(CASE s.rank WHEN 1 THEN s.border_length END), max(s.score), sum(NOT s.converged), r.seconds
             FROM zds_run r JOIN zds_scenario c ON c.id = r.scenario_id JOIN zds_solution s ON s.run_id = r.id
             GROUP BY r.id ORDER BY r.id",
        )?;
        let mut rows = query.query([])?;
        let mut runs = Vec::new();
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            runs.push(RunSummary {
                id,
                scenario: r.get(1)?,
                created_at: r.get(2)?,
                spec: parse(&r.get::<_, String>(3)?)?,
                solutions: r.get::<_, i64>(4)? as usize,
                best_score: r.get(5)?,
                best_border: r.get(6)?,
                worst_score: r.get(7)?,
                unconverged: r.get::<_, i64>(8)? as usize,
                variety: variety.get(&id).copied(),
                seconds: r.get(9)?,
            });
        }
        Ok(runs)
    }

    fn variety(&self) -> Result<HashMap<i64, Variety>, Error> {
        if !self.has_table("zds_zoning_code")? {
            return Ok(HashMap::new());
        }
        let mut query = self.db.prepare(
            "SELECT c.run_id, count(DISTINCT c.code), sum(c.code = best.code) FROM zds_zoning_code c
             JOIN zds_zoning_code best ON best.run_id = c.run_id AND best.rank = 1 GROUP BY c.run_id",
        )?;
        let rows = query.query_map([], |r| {
            let count = |i| r.get::<_, i64>(i).map(|n| n as usize);
            Ok((r.get(0)?, Variety { different: count(1)?, best: count(2)? }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every zoning of a run, best first.
    pub fn solutions(&self, run: i64) -> Result<Vec<Solution>, Error> {
        let mut query = self.db.prepare(
            "SELECT rank, score, border_length, converged FROM zds_solution WHERE run_id = ?1 ORDER BY rank",
        )?;
        let rows = query.query_map([run], |r| {
            Ok(Solution { rank: r.get(0)?, score: r.get(1)?, border_length: r.get(2)?, converged: r.get(3)?, same_as: None })
        })?;
        let mut solutions: Vec<Solution> = rows.collect::<Result<_, _>>()?;
        if self.has_table("zds_zoning_code")? {
            let mut query = self.db.prepare("SELECT code FROM zds_zoning_code WHERE run_id = ?1 ORDER BY rank")?;
            let codes: Vec<String> = query.query_map([run], |r| r.get(0))?.collect::<Result<_, _>>()?;
            for (solution, first) in solutions.iter_mut().zip(repeats(&codes)) {
                solution.same_as = first.map(|i| i as i64 + 1);
            }
        }
        Ok(solutions)
    }

    /// Each criterion's score as a share of what random zonings score. Empty for
    /// runs made before criteria were introduced.
    pub fn relative_scores(&self, run: i64, rank: i64) -> Result<Vec<f64>, Error> {
        if !self.has_table("zds_criterion_score")? {
            return Ok(vec![]);
        }
        let mut query = self.db.prepare(
            "SELECT relative_to_random FROM zds_criterion_score WHERE run_id = ?1 AND rank = ?2 ORDER BY criterion",
        )?;
        let rows = query.query_map([run, rank], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The least that each criterion of a run reached by itself, as a share of
    /// what random zonings score. Empty with one criterion, and for older runs.
    pub fn best_alone(&self, run: i64) -> Result<Vec<f64>, Error> {
        if !self.has_table("zds_criterion_alone")? {
            return Ok(vec![]);
        }
        let mut query = self.db.prepare("SELECT relative_to_random FROM zds_criterion_alone WHERE run_id = ?1 ORDER BY criterion")?;
        Ok(query.query_map([run], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }

    /// Area ids and zone numbers of one zoning; rank 1 is the run's best.
    pub fn zoning(&self, run: i64, rank: i64) -> Result<Vec<(String, u32)>, Error> {
        let mut query = self.db.prepare(
            "SELECT a.area_id, z.zone FROM zds_zoning z JOIN areas a ON a.fid = z.area WHERE z.run_id = ?1 AND z.rank = ?2 ORDER BY a.fid",
        )?;
        let zoning: Vec<_> = query.query_map([run, rank], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        if zoning.is_empty() { input(format!("there is no zoning {rank} in run {run}")) } else { Ok(zoning) }
    }

    /// Saves a zoning as a GeoPackage, shapefile, GeoParquet or CSV file,
    /// according to the ending of its name. Refuses to replace a project, or a
    /// file that this project was made from.
    pub fn export(&self, run: i64, rank: i64, content: Content, path: &Path) -> Result<(), Error> {
        self.check_not_a_source(path)?;
        let layer = self.layer()?;
        let zone_of: Vec<u32> = self.zoning(run, rank)?.into_iter().map(|(_, z)| z - 1).collect();
        let whole = |name: &str, values: &mut dyn Iterator<Item = usize>| Column {
            name: name.into(),
            values: values.map(|v| Value::Integer(v as i64)).collect(),
        };
        let crs = layer.crs.as_ref();
        if content == Content::Areas {
            let ids = Column { name: "AreaID".into(), values: layer.ids.iter().cloned().map(Value::Text).collect() };
            let zones = whole("ZoneID", &mut zone_of.iter().map(|&z| z as usize + 1));
            return Table { name: "areas", shapes: &layer.shapes, columns: vec![ids, zones], crs }.write(path);
        }
        let spec = self.run_spec(run)?;
        let mut areas = vec![0; spec.zones];
        zone_of.iter().for_each(|&z| areas[z as usize] += 1);
        let mut columns = vec![whole("ZoneID", &mut (1..=spec.zones)), whole("Areas", &mut areas.into_iter())];
        // A lite copy may have no totals, and then only the shapes are saved.
        let totals = if has_fields(&layer, &spec) { self.zone_totals(run, rank)? } else { self.stored_totals(run, rank, spec.zones)?.unwrap_or_default() };
        for (name, sums) in totals {
            // Counts stay whole numbers, also when the map stores them as decimals.
            let counts = sums.iter().all(|s| s.fract() == 0.0 && s.abs() < 1e15);
            let value = |s: f64| if counts { Value::Integer(s as i64) } else { Value::Number(s) };
            columns.push(Column { name, values: sums.into_iter().map(value).collect() });
        }
        let shapes = dissolve(&layer.shapes, &zone_of, spec.zones);
        Table { name: "zones", shapes: &shapes, columns, crs }.write(path)
    }

    /// Imported files, and whether each original has changed since.
    pub fn sources(&self) -> Result<Vec<Source>, Error> {
        let mut query = self.db.prepare("SELECT id, kind, path, sha256, key_field FROM zds_source ORDER BY id")?;
        let mut names = self.db.prepare("SELECT name FROM zds_field WHERE source_id = ?1 ORDER BY rowid")?;
        let mut rows = query.query([])?;
        let mut sources = Vec::new();
        while let Some(r) = rows.next()? {
            let path = PathBuf::from(r.get::<_, String>(2)?);
            let state = match fingerprint(&path) {
                Ok(hash) if hash == r.get::<_, String>(3)? => SourceState::Unchanged,
                Ok(_) => SourceState::Changed,
                Err(_) => SourceState::Missing,
            };
            let fields = names.query_map([r.get::<_, i64>(0)?], |r| r.get(0))?.collect::<Result<_, _>>()?;
            sources.push(Source { kind: r.get(1)?, path, fields, key: r.get(4)?, state });
        }
        Ok(sources)
    }
}

impl Default for ContiguitySpec {
    fn default() -> Self {
        Self { rule: Rule::Rook, tolerance: None, link_islands: false, edits: LinkEdits::default() }
    }
}

/// Whether there is a project at this path, whatever its name ends in.
fn is_project(path: &Path) -> bool {
    path.is_file()
        && Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|db| db.query_row("SELECT count(*) FROM zds_meta", [], |_| Ok(())))
            .is_ok()
}

fn choose<'a>(columns: &'a [Column], fields: &Fields) -> Result<Vec<&'a Column>, Error> {
    match fields {
        Fields::All => Ok(columns.iter().collect()),
        Fields::Named(names) => names.iter().map(|n| column(columns, n)).collect(),
    }
}

fn write_map(tx: &Transaction, layer: &Layer) -> Result<(), Error> {
    let srs = geopackage::add_layer(tx, "areas", "area_id TEXT NOT NULL UNIQUE", layer.crs.as_ref(), bounds(&layer.shapes))?;
    let mut insert = tx.prepare("INSERT INTO areas (fid, geom, area_id) VALUES (?1, ?2, ?3)")?;
    for ((fid, id), shape) in (1i64..).zip(&layer.ids).zip(&layer.shapes) {
        insert.execute(params![fid, to_gpkg(shape, srs), id])?;
    }
    geopackage::add_spatial_index(tx, "areas", &layer.shapes)
}

/// Makes every result a map layer for GIS programs: `zones_run_1` for the best
/// of run 1, `zones_run_1_rank_2` for the next, and so on. They are views and
/// copy no data. Older runs that lack some get them too.
fn add_result_layers(tx: &Transaction) -> Result<(), Error> {
    let mut query = tx.prepare("SELECT name FROM sqlite_master WHERE type = 'view'")?;
    let there: HashSet<String> = query.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let mut query = tx.prepare("SELECT run_id, rank FROM zds_solution ORDER BY run_id, rank")?;
    let results: Vec<(i64, i64)> = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    for (run, rank) in results {
        let name = if rank == 1 { format!("zones_run_{run}") } else { format!("zones_run_{run}_rank_{rank}") };
        if there.contains(&name) {
            continue;
        }
        add_view_layer(
            tx,
            &name,
            &format!("Zones of run {run}, result {rank} in order of score"),
            &format!("zds_zoning z ON z.area = a.fid AND z.run_id = {run} AND z.rank = {rank}"),
        )?;
    }
    Ok(())
}

/// Adds a view of the areas with their zones as a map layer. `zones` says where
/// the zones, called `z`, come from.
pub(crate) fn add_view_layer(tx: &Transaction, name: &str, description: &str, zones: &str) -> Result<(), Error> {
    tx.execute_batch(&format!(
        "CREATE VIEW {name} AS SELECT a.fid AS fid, a.geom AS geom, a.area_id AS area_id, z.zone AS zone_id
         FROM areas a JOIN {zones}"
    ))?;
    let mut contents = tx.prepare_cached(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, min_x, min_y, max_x, max_y, srs_id)
         SELECT ?1, data_type, ?1, ?2, min_x, min_y, max_x, max_y, srs_id FROM gpkg_contents WHERE table_name = 'areas'",
    )?;
    contents.execute([name, description])?;
    let mut geometry = tx.prepare_cached(
        "INSERT INTO gpkg_geometry_columns SELECT ?1, column_name, geometry_type_name, srs_id, z, m
         FROM gpkg_geometry_columns WHERE table_name = 'areas'",
    )?;
    geometry.execute([name])?;
    Ok(())
}

pub(crate) fn has_table(db: &Connection, name: &str) -> Result<bool, Error> {
    Ok(db.query_row("SELECT count(*) > 0 FROM sqlite_master WHERE name = ?1", [name], |r| r.get(0))?)
}

/// Adds columns to the areas table and records which file they came from.
fn add_columns(tx: &Transaction, kind: &str, path: &Path, hash: &str, key: Option<&str>, columns: &[&Column]) -> Result<(), Error> {
    let full = std::path::absolute(path)?;
    tx.execute(
        "INSERT INTO zds_source (kind, path, sha256, key_field) VALUES (?1, ?2, ?3, ?4)",
        params![kind, full.to_string_lossy(), hash, key],
    )?;
    let source = tx.last_insert_rowid();
    let mut names = Vec::new();
    for column in columns {
        // Names used by the project itself get a suffix instead of a clash.
        let reserved = RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&column.name));
        let name = if reserved { format!("{}_source", column.name) } else { column.name.clone() };
        let taken: bool = tx.query_row("SELECT count(*) > 0 FROM pragma_table_info('areas') WHERE name = ?1 COLLATE NOCASE", [&name], |r| r.get(0))?;
        if taken {
            return input(format!("the project already has a field called {name}"));
        }
        let has = |test: fn(&Value) -> bool| column.values.iter().any(test);
        let sql_type = if has(|v| matches!(v, Value::Text(_))) {
            "TEXT"
        } else if has(|v| matches!(v, Value::Number(_))) {
            "DOUBLE"
        } else {
            "INTEGER"
        };
        tx.execute_batch(&format!("ALTER TABLE areas ADD COLUMN {} {sql_type}", quote(&name)))?;
        tx.execute("INSERT INTO zds_field VALUES (?1, ?2, ?3)", params![name, source, column.name])?;
        names.push(name);
    }
    if names.is_empty() {
        return Ok(());
    }
    let set: Vec<_> = names.iter().map(|n| format!("{} = ?", quote(n))).collect();
    let mut update = tx.prepare(&format!("UPDATE areas SET {} WHERE fid = ?", set.join(", ")))?;
    for row in 0..columns[0].values.len() {
        let cells = columns.iter().map(|c| match &c.values[row] {
            Value::Missing => Cell::Null,
            Value::Integer(v) => Cell::Integer(*v),
            Value::Number(v) => Cell::Real(*v),
            Value::Text(s) => Cell::Text(s.clone()),
        });
        update.execute(params_from_iter(cells.chain([Cell::Integer(row as i64 + 1)])))?;
    }
    Ok(())
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(crate) fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("settings are plain data")
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Error> {
    serde_json::from_str(text).map_err(|e| Error::Input(format!("saved settings could not be read: {e}")))
}
