//! How certain borders are, for the runs and studies in a project: exactly from
//! a study that visited all zonings, and estimated by walking for a run.

use crate::{
    certainty::{Certainty, Ground, MOST_PERCENT, WALKS, estimate},
    contiguity::shared_lines,
    display::display_lines,
    error::{Error, input},
    graph::Graph,
    layer::Layer,
    partition::Partition,
    project::{Project, has_table, parse},
    search::{Control, Typical},
    spec::Spec,
};
use rusqlite::{Transaction, params};
use std::{collections::HashSet, fs, path::Path};

/// Shares are of all zonings at most `percent` worse than the best, not only of
/// those between the last percent and this one. Pairs that none separates are left out.
const TABLES: &str = "CREATE TABLE IF NOT EXISTS zds_study_good (
  study_id INTEGER NOT NULL REFERENCES zds_study(id), percent INTEGER NOT NULL, zonings INTEGER NOT NULL,
  PRIMARY KEY (study_id, percent)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS zds_study_border (
  study_id INTEGER NOT NULL, percent INTEGER NOT NULL, area INTEGER NOT NULL, neighbour INTEGER NOT NULL, share REAL NOT NULL,
  PRIMARY KEY (study_id, percent, area, neighbour),
  FOREIGN KEY (study_id, percent) REFERENCES zds_study_good(study_id, percent)) WITHOUT ROWID;";

/// How often good zonings put a border between neighbouring areas.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Borders {
    /// How much worse than the best still counts as good.
    pub percent: usize,
    /// Number of good zonings, if all were visited.
    pub zonings: Option<u64>,
    /// For estimates, the typical error to expect in a share, at least.
    pub doubt: Option<f64>,
    /// For estimates, the different good zonings that the walks began from.
    pub starts: Option<usize>,
    pub borders: Vec<Border>,
    /// Distance under which positions on the map count as equal, if it was set.
    #[serde(skip)]
    tolerance: Option<f64>,
}

/// Two neighbours that some good zoning separates.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Border {
    /// Positions of the areas in the map, from 0.
    pub areas: (u32, u32),
    pub share: f64,
}

/// Leaves out the pairs that no zoning separates.
fn listed(graph: &Graph, shares: Vec<f64>) -> Vec<Border> {
    let all = graph.edges().zip(shares);
    all.filter(|(_, share)| *share > 0.0).map(|((a, b, _), share)| Border { areas: (a, b), share }).collect()
}

fn check(percent: usize) -> Result<(), Error> {
    if (1..=MOST_PERCENT).contains(&percent) { Ok(()) } else { input(format!("the percentage must be from 1 to {MOST_PERCENT}")) }
}

/// Stores what a study found out about borders.
pub(crate) fn store(tx: &Transaction, study: i64, graph: &Graph, certainty: &Certainty) -> Result<(), Error> {
    tx.execute_batch(TABLES)?;
    let mut row = tx.prepare_cached("INSERT INTO zds_study_border VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for percent in 1..=MOST_PERCENT {
        let (zonings, shares) = certainty.within(percent);
        tx.execute("INSERT INTO zds_study_good VALUES (?1, ?2, ?3)", params![study, percent as i64, zonings as i64])?;
        for Border { areas: (a, b), share } in listed(graph, shares) {
            row.execute(params![study, percent as i64, a + 1, b + 1, share])?;
        }
    }
    Ok(())
}

impl Project {
    /// How certain borders are, by all zonings of a study. Nothing if the study
    /// did not visit all, or was made before this was worked out.
    pub fn study_borders(&self, study: i64, percent: usize) -> Result<Option<Borders>, Error> {
        check(percent)?;
        if !has_table(&self.db, "zds_study_good")? {
            return Ok(None);
        }
        let mut good = self.db.prepare("SELECT zonings FROM zds_study_good WHERE study_id = ?1 AND percent = ?2")?;
        let Some(zonings) = good.query_map([study, percent as i64], |r| r.get::<_, i64>(0))?.next().transpose()? else {
            return Ok(None);
        };
        let settings: String = self.db.query_row("SELECT settings FROM zds_study WHERE id = ?1", [study], |r| r.get(0))?;
        let spec: Spec = parse(&settings)?;
        let mut query = self.db.prepare(
            "SELECT area - 1, neighbour - 1, share FROM zds_study_border WHERE study_id = ?1 AND percent = ?2 ORDER BY area, neighbour",
        )?;
        let rows = query.query_map([study, percent as i64], |r| Ok(Border { areas: (r.get(0)?, r.get(1)?), share: r.get(2)? }))?;
        let borders = rows.collect::<Result<_, _>>()?;
        Ok(Some(Borders { percent, zonings: Some(zonings as u64), doubt: None, starts: None, borders, tolerance: spec.contiguity.tolerance }))
    }

    /// Estimates how certain borders are, walking among good zonings from the
    /// best that a run found. More `effort` means longer walks. Nothing is
    /// stored: the same run gives the same answer again.
    pub fn run_borders(&mut self, run: i64, percent: usize, effort: u64, control: &Control) -> Result<Borders, Error> {
        check(percent)?;
        let spec = self.run_spec(run)?;
        let layer = self.layer_for(&spec)?;
        let (_, graph) = self.contiguity(&spec.contiguity, &layer)?;
        let objective = spec.objective(&layer)?;
        let typical = Typical::find(&graph, &objective, &spec.settings(), control)?;
        let within = 1.0 + percent as f64 / 100.0;

        let mut query = self.db.prepare("SELECT rank, combined FROM zds_solution WHERE run_id = ?1 ORDER BY rank")?;
        let ranks: Vec<(i64, f64)> = query.query_map([run], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        // Stored scores choose what to read, with room for versions that scored
        // a little differently. The scores that count are worked out again.
        let most = ranks.first().map_or(0.0, |r| r.1) * within * 1.001;
        let mut zones = self.db.prepare("SELECT zone - 1 FROM zds_zoning WHERE run_id = ?1 AND rank = ?2 ORDER BY area")?;
        let (mut seen, mut starts) = (HashSet::new(), Vec::new());
        for (rank, _) in ranks.iter().filter(|r| r.1 <= most) {
            let zone_of: Vec<u32> = zones.query_map([run, *rank], |r| r.get(0))?.collect::<Result<_, _>>()?;
            if starts.len() < WALKS && seen.insert(numbered(&zone_of, spec.zones)) {
                let partition = Partition::new(&graph, zone_of, spec.zones)?;
                let (_, combined) = typical.totals(&partition.scores(&objective), partition.cut(&graph));
                starts.push((combined, partition));
            }
        }
        starts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some(best) = starts.first().map(|s| s.0) else { return input(format!("run {run} has no zonings")) };
        // Rounding must not put the best itself outside.
        let limit = best * within + 1e-9 * best.abs().max(1e-6);
        let starts: Vec<Partition> = starts.into_iter().filter(|s| s.0 <= limit).map(|s| s.1).collect();
        let ground = Ground { graph: &graph, objective: &objective, typical: &typical, fewest: spec.fewest };
        let found = estimate(&ground, &starts, limit, effort.max(1), spec.seed, control)?;
        Ok(Borders {
            percent,
            zonings: None,
            doubt: Some(found.doubt),
            starts: Some(starts.len()),
            borders: listed(&graph, found.shares),
            tolerance: spec.contiguity.tolerance,
        })
    }

    pub(crate) fn run_spec(&self, run: i64) -> Result<Spec, Error> {
        let found = self.runs()?.into_iter().find(|r| r.id == run);
        found.map(|r| r.spec).ok_or_else(|| Error::Input(format!("there is no run {run}")))
    }

    /// Saves borders as a .csv table of pairs of areas, or as lines in a
    /// .geojson file, by the ending of the name.
    pub fn export_borders(&self, borders: &Borders, path: &Path) -> Result<(), Error> {
        self.check_not_a_source(path)?;
        let ending = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
        let layer = self.layer()?;
        let text = match &ending[..] {
            "csv" => {
                let quoted = |u: u32| {
                    let id = &layer.ids[u as usize];
                    if id.contains([',', '"', '\n', '\r']) { format!("\"{}\"", id.replace('"', "\"\"")) } else { id.clone() }
                };
                let rows = borders.borders.iter().map(|b| format!("{},{},{}\n", quoted(b.areas.0), quoted(b.areas.1), b.share));
                "area,neighbour,share\n".to_owned() + &rows.collect::<String>()
            }
            "geojson" => {
                let (located, text) = border_lines(&layer, borders)?;
                if !located {
                    return input("this map has no known coordinate system, which GeoJSON needs; save a .csv table instead");
                }
                text
            }
            _ => return input("the name of the file must end in .csv or .geojson"),
        };
        Ok(fs::write(path, text)?)
    }
}

/// Borders as GeoJSON lines in longitude and latitude, and whether the map's
/// place on earth is known. Areas joined by a link, not a border, have no line.
pub fn border_lines(layer: &Layer, borders: &Borders) -> Result<(bool, String), Error> {
    let pairs: Vec<(u32, u32)> = borders.borders.iter().map(|b| b.areas).collect();
    let lines = shared_lines(&layer.rings(), borders.tolerance, &pairs)?;
    let properties = |i: usize| {
        let Border { areas: (a, b), share } = borders.borders[i];
        let ids = [a, b].map(|u| serde_json::to_string(&layer.ids[u as usize]).expect("ids are text"));
        format!(r#"{{"area":{},"neighbour":{},"share":{share:.4}}}"#, ids[0], ids[1])
    };
    display_lines(layer, &lines, properties)
}

/// Numbers zones in the order they are met, so equal zonings look the same.
fn numbered(zone_of: &[u32], zones: usize) -> Vec<u32> {
    let mut names = vec![u32::MAX; zones];
    let mut next = 0;
    let name = |&z: &u32| {
        let name = &mut names[z as usize];
        if *name == u32::MAX {
            *name = next;
            next += 1;
        }
        *name
    };
    zone_of.iter().map(name).collect()
}
