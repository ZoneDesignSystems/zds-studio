//! Scale and zoning effects: how migration indicators and distance decay change
//! with the number of zones, and between zonings with the same number.
//!
//! As in the IMAGE Studio (Stillwell, Daras and Bell 2018), many random zonings
//! are made for each number of zones. The slopes against the logarithm of the
//! number of zones follow Rees and others (2017), equations 6 to 8.

use crate::{
    error::{Error, input},
    flows::Flow,
    graph::Graph,
    indicators::{Data, Ground, system},
    interaction::{MOST_PLACES, ModelSpec, fit_zones},
    partition::Partition,
    project::{Project, has_table, json, parse},
    search::Control,
    spec::ContiguitySpec,
    zonings::{MOST_UNITS, Units, Zonings},
};
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::atomic::{AtomicUsize, Ordering}, time::Instant};

const TABLES: &str = "CREATE TABLE IF NOT EXISTS zds_scale (
  id INTEGER PRIMARY KEY, flow_set_id INTEGER NOT NULL REFERENCES zds_flow_set(id), settings TEXT NOT NULL,
  fair INTEGER NOT NULL, app_version TEXT NOT NULL, seconds REAL NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE IF NOT EXISTS zds_scale_indicator (
  scale_id INTEGER NOT NULL REFERENCES zds_scale(id), indicator TEXT NOT NULL, position INTEGER NOT NULL, name TEXT NOT NULL,
  unit TEXT NOT NULL, areas REAL, PRIMARY KEY (scale_id, indicator)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS zds_scale_summary (
  scale_id INTEGER NOT NULL, indicator TEXT NOT NULL, zones INTEGER NOT NULL, zonings INTEGER NOT NULL, defined INTEGER NOT NULL,
  least REAL, most REAL, mean REAL, deviation REAL, percentile_5 REAL, percentile_25 REAL, median REAL, percentile_75 REAL,
  percentile_95 REAL, PRIMARY KEY (scale_id, indicator, zones),
  FOREIGN KEY (scale_id, indicator) REFERENCES zds_scale_indicator(scale_id, indicator)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS zds_scale_value (
  scale_id INTEGER NOT NULL, indicator TEXT NOT NULL, zones INTEGER NOT NULL, zoning INTEGER NOT NULL, value REAL,
  PRIMARY KEY (scale_id, indicator, zones, zoning),
  FOREIGN KEY (scale_id, indicator) REFERENCES zds_scale_indicator(scale_id, indicator)) WITHOUT ROWID;";

/// These are the same for every zoning.
const FIXED: [&str; 5] = ["G_Pop", "G_Area", "G_PopD", "G_MeanMDAll", "G_MedMDAll"];
/// Those that Rees and others fit against the number of zones.
const SLOPED: [&str; 3] = ["G_CMI", "G_MEI", "G_NMR"];
/// They use no fewer zones, since values swing widely below.
const FEWEST_FOR_SLOPE: usize = 20;
/// Zonings at one number of zones, and numbers of zones.
const MOST_EACH: usize = 10_000;
const MOST_NUMBERS: usize = 1000;
/// Memory that zonings in work at the same time may take together, roughly.
const ROOM: usize = 1 << 30;

/// Which zonings to compare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Compared {
    /// Random ones, `each` for every number of zones: `from`, then every `step`
    /// more, up to `to`.
    Random { contiguity: ContiguitySpec, from: usize, to: usize, step: usize, each: usize, seed: u64 },
    /// All zonings of runs, which must differ in their number of zones.
    Runs { runs: Vec<i64> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleSpec {
    /// Name of the set of flows.
    pub flows: String,
    /// Field with the people that rates are for.
    pub population: Option<String>,
    /// Fewest movers that connect two zones.
    pub least: f64,
    /// Whether to fit the distance model to every zoning, and which.
    pub model: Option<ModelSpec>,
    pub compared: Compared,
}

/// How the values of zonings with the same number of zones spread. All are
/// absent if no zoning has a value.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spread {
    pub zones: usize,
    pub zonings: usize,
    /// Zonings that have a value.
    pub defined: usize,
    pub least: Option<f64>,
    pub most: Option<f64>,
    pub mean: Option<f64>,
    /// Standard deviation.
    pub deviation: Option<f64>,
    /// 5%, 25%, 50%, 75% and 95%.
    pub percentiles: [Option<f64>; 5],
}

/// Line through the means: `mean = start + slope × log10(zones)`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trend {
    pub start: f64,
    pub slope: f64,
    pub r_squared: f64,
    /// Fewest zones of the means used.
    pub from: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScaleIndicator {
    /// Short name, as in the IMAGE Studio.
    pub key: String,
    pub name: String,
    pub unit: String,
    /// Value of the areas themselves.
    pub areas: Option<f64>,
    /// In order of zones.
    pub spreads: Vec<Spread>,
    pub trend: Option<Trend>,
}

/// A stored comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scales {
    pub id: i64,
    pub created_at: String,
    pub seconds: f64,
    pub spec: ScaleSpec,
    /// Whether every possible zoning was as likely as any other.
    pub fair: bool,
    /// Whether the value of each zoning is kept. Lite copies can lack them.
    pub every_value: bool,
    pub indicators: Vec<ScaleIndicator>,
}

/// Bytes that a comparison adds to the project.
pub fn scale_bytes(zonings: usize, model: bool) -> u64 {
    60_000 + zonings as u64 * if model { 21 } else { 18 } * 33
}

impl Spread {
    fn new(zones: usize, values: &[Option<f64>]) -> Self {
        let mut known: Vec<f64> = values.iter().flatten().copied().collect();
        known.sort_by(f64::total_cmp);
        let some = |v: f64| (!known.is_empty()).then_some(v);
        let n = known.len() as f64;
        // From the first value, so that equal values have exactly their own mean.
        let first = known.first().copied().unwrap_or(0.0);
        let mean = first + known.iter().map(|v| v - first).sum::<f64>() / n;
        let squares: f64 = known.iter().map(|v| (v - mean).powi(2)).sum();
        // Between the two nearest values, as most programs do it.
        let percentile = |share: f64| {
            let at = share * (n - 1.0);
            let (low, high) = (*known.get(at.floor() as usize)?, *known.get(at.ceil() as usize)?);
            Some(low + (high - low) * at.fract())
        };
        Self {
            zones,
            zonings: values.len(),
            defined: known.len(),
            least: known.first().copied(),
            most: known.last().copied(),
            mean: some(mean),
            deviation: some((squares / n).sqrt()),
            percentiles: [0.05, 0.25, 0.5, 0.75, 0.95].map(percentile),
        }
    }
}

/// Fits a line through the means, if the indicator is one of those that follow one.
fn trend(key: &str, spreads: &[Spread]) -> Option<Trend> {
    if !SLOPED.contains(&key) {
        return None;
    }
    let used = spreads.iter().filter(|s| s.zones >= FEWEST_FOR_SLOPE).filter_map(|s| Some((s.zones, s.mean?)));
    let (zones, y): (Vec<usize>, Vec<f64>) = used.unzip();
    if zones.len() < 3 {
        return None;
    }
    let n = zones.len() as f64;
    let x: Vec<f64> = zones.iter().map(|&z| (z as f64).log10()).collect();
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let sum = |f: &dyn Fn(f64, f64) -> f64| x.iter().zip(&y).map(|(x, y)| f(x - mx, y - my)).sum::<f64>();
    let (xx, xy, yy) = (sum(&|x, _| x * x), sum(&|x, y| x * y), sum(&|_, y| y * y));
    let slope = xy / xx;
    let r_squared = if yy > 0.0 { xy * xy / (xx * yy) } else { 1.0 };
    Some(Trend { start: my - slope * mx, slope, r_squared, from: zones[0] })
}

/// Makes random zonings that can be made again one by one.
struct Maker<'a> {
    graph: &'a Graph,
    seed: u64,
    fair: bool,
}

impl Maker<'_> {
    /// All possible zonings of a small map, to draw from fairly.
    fn all(&self, zones: usize, control: &Control) -> Result<Option<Zonings>, Error> {
        Ok(if self.fair { Zonings::new(self.graph, zones, 1, control)?.filter(|z| z.count() > 0) } else { None })
    }

    /// The zoning with this number, from 1. It does not depend on what else is made.
    fn make(&self, all: Option<&Zonings>, zones: usize, number: usize) -> Result<Vec<u32>, Error> {
        let mut rng = ChaCha8Rng::seed_from_u64(self.seed);
        rng.set_stream(((zones as u64) << 32) | number as u64);
        let Some(all) = all else { return Ok(Partition::random(self.graph, zones, &mut rng)?.zone_of().to_vec()) };
        let drawn: Vec<Units> = all.zoning(rng.random_range(0..all.count()));
        let zone = |unit: usize| drawn.iter().position(|z| z >> unit & 1 == 1).expect("every area has a zone") as u32;
        Ok((0..self.graph.len()).map(zone).collect())
    }
}

/// Checks the numbers of zones wanted, and lists them.
fn numbers(from: usize, to: usize, step: usize, each: usize, areas: usize) -> Result<Vec<usize>, Error> {
    if from < 2 || to < from || to > areas {
        return input(format!("the numbers of zones must go from 2 or more up to at most {areas}"));
    }
    if step == 0 || each == 0 || each > MOST_EACH {
        return input(format!("the step must be at least 1, with 1 to {MOST_EACH} zonings for each number of zones"));
    }
    let numbers: Vec<usize> = (from..=to).step_by(step).collect();
    if numbers.len() > MOST_NUMBERS {
        return input(format!("that is {} numbers of zones, and at most {MOST_NUMBERS} can be compared; take larger steps", numbers.len()));
    }
    Ok(numbers)
}

/// What every zoning is measured with.
struct Meter<'a> {
    flows: &'a [Flow],
    ground: &'a Ground,
    population: Option<&'a [f64]>,
    least: f64,
    model: Option<ModelSpec>,
}

/// Short name, name, unit and value.
type Measured = Vec<(&'static str, String, &'static str, Option<f64>)>;

impl Meter<'_> {
    fn measure(&self, zone_of: Vec<u32>, zones: usize, control: &Control) -> Result<Measured, Error> {
        if control.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let model = match self.model {
            Some(spec) if zones <= MOST_PLACES => match fit_zones(self.flows, self.ground, &zone_of, zones, spec, control) {
                Ok(model) => Some(model),
                // Some zonings cannot be modelled, such as those with two zones.
                Err(Error::Input(_)) => None,
                Err(e) => return Err(e),
            },
            _ => None,
        };
        let data = Data { flows: self.flows, ground: self.ground, population: self.population, zone_of, zones, least: self.least };
        let mut found: Measured = system(&data).into_iter().filter(|i| !FIXED.contains(&i.key)).map(|i| (i.key, i.name, i.unit, i.value)).collect();
        if let Some(spec) = self.model {
            let per = match (spec.decay, self.ground.distance_unit) {
                (crate::interaction::Decay::Power, _) => "",
                (_, "km") => "per km",
                _ => "per map unit",
            };
            found.push(("Beta", "Distance decay (beta)".into(), per, model.as_ref().map(|m| m.beta)));
            found.push(("R2", "R² of the distance model".into(), "", model.as_ref().map(|m| m.r_squared)));
            found.push(("Dissimilarity", "Movers the distance model misplaces".into(), "%", model.as_ref().map(|m| m.dissimilarity)));
        }
        Ok(found)
    }

    /// How many zonings may be in work at the same time.
    fn together(&self, zones: usize) -> usize {
        let model = if self.model.is_some() { 48 * zones * zones } else { 0 };
        (ROOM / (100 * self.flows.len() + model + 1)).clamp(1, 512)
    }
}

impl Project {
    /// Measures many zonings and stores every value. A cancelled comparison
    /// stores nothing. Returns its id.
    pub fn compare_scales(&mut self, spec: &ScaleSpec, control: &Control) -> Result<i64, Error> {
        let clock = Instant::now();
        let layer = self.layer()?;
        let set = self.flow_set(&spec.flows)?.id;
        let ground = Ground::new(&layer)?;
        let mut flows = self.flows(&spec.flows)?;
        if spec.model.is_some_and(|m| m.inside) && !flows.iter().any(|f| f.0 == f.1) {
            return input("these flows have no moves inside areas, so those cannot be modelled");
        }
        // In order of distance, which spares sorting them for every median.
        flows.sort_by(|a, b| ground.distance(a.0, a.1).total_cmp(&ground.distance(b.0, b.1)));
        let people = spec.population.as_deref().map(|field| layer.numbers(field)).transpose()?;
        let meter = Meter { flows: &flows, ground: &ground, population: people.as_deref(), least: spec.least, model: spec.model };
        let areas = meter.measure((0..layer.len() as u32).collect(), layer.len(), control)?;

        let done = AtomicUsize::new(0);
        let mut fair = false;
        let mut found: BTreeMap<usize, Vec<Measured>> = BTreeMap::new();
        let mut measure = |zones: usize, count: usize, total: usize, zoning: &(dyn Fn(usize) -> Result<Vec<u32>, Error> + Sync)| -> Result<(), Error> {
            let mut values = Vec::with_capacity(count);
            let numbers: Vec<usize> = (1..=count).collect();
            for some in numbers.chunks(meter.together(zones)) {
                let part: Result<Vec<Measured>, Error> = some.par_iter().with_max_len(1).map(|&number| {
                    let measured = meter.measure(zoning(number)?, zones, control)?;
                    control.reach(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                    Ok(measured)
                }).collect();
                values.extend(part?);
            }
            found.insert(zones, values);
            Ok(())
        };
        match &spec.compared {
            Compared::Random { contiguity, from, to, step, each, seed } => {
                let numbers = numbers(*from, *to, *step, *each, layer.len())?;
                let (_, graph) = self.contiguity(contiguity, &layer)?;
                // The most demanding number first, so that problems show at once.
                Partition::random(&graph, *from, &mut ChaCha8Rng::seed_from_u64(0))?;
                let mut maker = Maker { graph: &graph, seed: *seed, fair: graph.len() <= MOST_UNITS };
                // All fair, or none: the effect of scale must not mix with that of the method.
                if maker.fair {
                    for &zones in &numbers {
                        if maker.all(zones, &Control::default())?.is_none() {
                            maker.fair = false;
                            break;
                        }
                        if control.is_cancelled() {
                            return Err(Error::Cancelled);
                        }
                    }
                }
                fair = maker.fair;
                for &zones in &numbers {
                    let all = maker.all(zones, &Control::default())?;
                    measure(zones, *each, numbers.len() * each, &|number| maker.make(all.as_ref(), zones, number))?;
                }
            }
            Compared::Runs { runs } => {
                if runs.is_empty() {
                    return input("choose at least one run");
                }
                let sizes = runs.iter().map(|&run| Ok((self.run_spec(run)?.zones, run, self.solutions(run)?.len()))).collect::<Result<Vec<_>, Error>>()?;
                let total = sizes.iter().map(|s| s.2).sum();
                for (i, &(zones, run, count)) in sizes.iter().enumerate() {
                    if let Some(other) = sizes[..i].iter().find(|s| s.0 == zones) {
                        return input(format!("runs {} and {run} both have {zones} zones; compare them one at a time", other.1));
                    }
                    let list: Vec<Vec<u32>> = (1..=count as i64)
                        .map(|rank| Ok(self.zoning(run, rank)?.into_iter().map(|(_, z)| z - 1).collect()))
                        .collect::<Result<_, Error>>()?;
                    measure(zones, count, total, &|number| Ok(list[number - 1].clone()))?;
                }
            }
        }
        let tx = self.db.transaction()?;
        tx.execute_batch(TABLES)?;
        tx.execute(
            "INSERT INTO zds_scale (flow_set_id, settings, fair, app_version, seconds) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![set, json(spec), fair, env!("CARGO_PKG_VERSION"), clock.elapsed().as_secs_f64()],
        )?;
        let id = tx.last_insert_rowid();
        store(&tx, id, &areas, &found)?;
        tx.commit()?;
        Ok(id)
    }

    /// Every comparison, oldest first.
    pub fn scales(&self) -> Result<Vec<Scales>, Error> {
        if !has_table(&self.db, "zds_scale")? {
            return Ok(vec![]);
        }
        let mut query = self.db.prepare(
            "SELECT id, created_at, seconds, settings, fair, EXISTS (SELECT 1 FROM zds_scale_value v WHERE v.scale_id = s.id) FROM zds_scale s ORDER BY id",
        )?;
        let mut indicators = self.db.prepare("SELECT indicator, name, unit, areas FROM zds_scale_indicator WHERE scale_id = ?1 ORDER BY position")?;
        let mut spreads = self.db.prepare(
            "SELECT zones, zonings, defined, least, most, mean, deviation, percentile_5, percentile_25, median, percentile_75, percentile_95
             FROM zds_scale_summary WHERE scale_id = ?1 AND indicator = ?2 ORDER BY zones",
        )?;
        let mut rows = query.query([])?;
        let mut found = Vec::new();
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let mut list = indicators
                .query_map([id], |i| Ok(ScaleIndicator { key: i.get(0)?, name: i.get(1)?, unit: i.get(2)?, areas: i.get(3)?, spreads: vec![], trend: None }))?
                .collect::<Result<Vec<_>, _>>()?;
            for i in &mut list {
                let read = spreads.query_map(params![id, i.key], |s| {
                    let count = |at| s.get::<_, i64>(at).map(|n| n as usize);
                    Ok(Spread {
                        zones: count(0)?, zonings: count(1)?, defined: count(2)?, least: s.get(3)?, most: s.get(4)?, mean: s.get(5)?, deviation: s.get(6)?,
                        percentiles: [s.get(7)?, s.get(8)?, s.get(9)?, s.get(10)?, s.get(11)?],
                    })
                })?;
                i.spreads = read.collect::<Result<_, _>>()?;
                i.trend = trend(&i.key, &i.spreads);
            }
            found.push(Scales {
                id,
                created_at: r.get(1)?,
                seconds: r.get(2)?,
                spec: parse(&r.get::<_, String>(3)?)?,
                fair: r.get(4)?,
                every_value: r.get(5)?,
                indicators: list,
            });
        }
        Ok(found)
    }

    fn scale(&self, id: i64) -> Result<Scales, Error> {
        self.scales()?.into_iter().find(|s| s.id == id).ok_or_else(|| Error::Input(format!("there is no comparison {id}")))
    }

    /// Takes a comparison out of the project.
    pub fn remove_scale(&mut self, id: i64) -> Result<(), Error> {
        self.scale(id)?;
        let tx = self.db.transaction()?;
        remove(&tx, id)?;
        Ok(tx.commit()?)
    }

    /// Zone of each area, from 0, in one of the zonings compared. Random ones are
    /// not stored but made again, which gives exactly the same zones.
    pub fn scale_zoning(&self, id: i64, zones: usize, number: usize) -> Result<Vec<u32>, Error> {
        let (settings, fair): (String, bool) = match has_table(&self.db, "zds_scale")? {
            true => self.db.query_row("SELECT settings, fair FROM zds_scale WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?,
            false => None,
        }
        .ok_or_else(|| Error::Input(format!("there is no comparison {id}")))?;
        match parse::<ScaleSpec>(&settings)?.compared {
            Compared::Random { contiguity, from, to, step, each, seed } => {
                let layer = self.layer()?;
                if !numbers(from, to, step, each, layer.len())?.contains(&zones) || number == 0 || number > each {
                    return input(format!("comparison {id} has no zoning {number} with {zones} zones"));
                }
                let (graph, _) = contiguity.build(&layer)?;
                let maker = Maker { graph: &graph, seed, fair };
                maker.make(maker.all(zones, &Control::default())?.as_ref(), zones, number)
            }
            Compared::Runs { runs } => {
                for run in runs {
                    if self.run_spec(run)?.zones == zones {
                        return Ok(self.zoning(run, number as i64)?.into_iter().map(|(_, z)| z - 1).collect());
                    }
                }
                input(format!("comparison {id} has no run with {zones} zones"))
            }
        }
    }

    /// Saves one of the zonings compared as a .csv table.
    pub fn export_scale_zoning(&self, id: i64, zones: usize, number: usize, path: &Path) -> Result<(), Error> {
        let zone_of = self.scale_zoning(id, zones, number)?;
        let ids = self.layer()?.ids;
        self.write_table(path, ["AreaID", "ZoneID"], ids.into_iter().zip(zone_of).map(|(id, z)| [id, (z + 1).to_string()]))
    }

    /// Saves a comparison as a .csv table: a row for each indicator and number of
    /// zones or, with `every`, for each value of each zoning.
    pub fn export_scale(&self, id: i64, every: bool, path: &Path) -> Result<(), Error> {
        let scale = self.scale(id)?;
        let text = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        let (flows, field) = (scale.spec.flows.clone(), scale.spec.population.clone().unwrap_or_default());
        let version = || env!("CARGO_PKG_VERSION").to_owned();
        if !every {
            let rows = scale.indicators.iter().flat_map(|i| {
                let (flows, field) = (&flows, &field);
                i.spreads.iter().map(move |s| {
                    let [p5, p25, p50, p75, p95] = s.percentiles.map(text);
                    [
                        flows.clone(), field.clone(), i.name.clone(), i.key.clone(), i.unit.clone(), s.zones.to_string(), s.zonings.to_string(),
                        s.defined.to_string(), text(s.mean), text(s.deviation), text(s.least), p5, p25, p50, p75, p95, text(s.most), text(i.areas), version(),
                    ]
                })
            });
            let header = [
                "Flows", "PopulationField", "Indicator", "ShortName", "Unit", "Zones", "Zonings", "WithValue", "Mean", "StandardDeviation", "Lowest",
                "Percentile5", "Percentile25", "Median", "Percentile75", "Percentile95", "Highest", "Areas", "Version",
            ];
            return self.write_table(path, header, rows);
        }
        if !scale.every_value {
            return input("this lite copy has no values of single zonings; save the summary instead");
        }
        let mut query = self.db.prepare("SELECT zones, zoning, value FROM zds_scale_value WHERE scale_id = ?1 AND indicator = ?2 ORDER BY zones, zoning")?;
        let mut rows = Vec::new();
        for i in &scale.indicators {
            let mut found = query.query(params![id, i.key])?;
            while let Some(r) = found.next()? {
                let (zones, zoning, value): (i64, i64, Option<f64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
                rows.push([flows.clone(), field.clone(), zones.to_string(), zoning.to_string(), i.name.clone(), i.key.clone(), text(value), i.unit.clone(), version()]);
            }
        }
        self.write_table(path, ["Flows", "PopulationField", "Zones", "Zoning", "Indicator", "ShortName", "Value", "Unit", "Version"], rows.into_iter())
    }
}

fn store(tx: &Transaction, id: i64, areas: &Measured, found: &BTreeMap<usize, Vec<Measured>>) -> Result<(), Error> {
    let mut indicator = tx.prepare("INSERT INTO zds_scale_indicator VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    let mut summary = tx.prepare("INSERT INTO zds_scale_summary VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)")?;
    let mut value = tx.prepare("INSERT INTO zds_scale_value VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for (at, (key, name, unit, own)) in areas.iter().enumerate() {
        indicator.execute(params![id, key, at as i64, name, unit, own])?;
        for (&zones, zonings) in found {
            let values: Vec<Option<f64>> = zonings.iter().map(|z| z[at].3).collect();
            let s = Spread::new(zones, &values);
            let [p5, p25, p50, p75, p95] = s.percentiles;
            summary.execute(params![id, key, zones as i64, s.zonings as i64, s.defined as i64, s.least, s.most, s.mean, s.deviation, p5, p25, p50, p75, p95])?;
            for (number, v) in (1i64..).zip(values) {
                value.execute(params![id, key, zones as i64, number, v])?;
            }
        }
    }
    Ok(())
}

fn remove(tx: &Transaction, id: i64) -> Result<(), Error> {
    for table in ["zds_scale_value", "zds_scale_summary", "zds_scale_indicator"] {
        tx.execute(&format!("DELETE FROM {table} WHERE scale_id = ?1"), [id])?;
    }
    tx.execute("DELETE FROM zds_scale WHERE id = ?1", [id])?;
    Ok(())
}

/// Takes out the comparisons that were made with a set of flows.
pub(crate) fn remove_of_flows(tx: &Transaction, set: i64) -> Result<(), Error> {
    if !has_table(tx, "zds_scale")? {
        return Ok(());
    }
    let ids: Vec<i64> = tx.prepare("SELECT id FROM zds_scale WHERE flow_set_id = ?1")?.query_map([set], |r| r.get(0))?.collect::<Result<_, _>>()?;
    ids.into_iter().try_for_each(|id| remove(tx, id))
}
