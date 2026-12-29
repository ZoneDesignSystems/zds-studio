//! Migration indicators and flows for the areas of a project or for one of its
//! zonings, and saving them.

use crate::{
    dissolve::dissolve,
    error::{Error, input},
    display::display_lines,
    export::Table,
    flows::Flow,
    geometry::inner_point,
    indicators::{Data, Ground, Indicator, LocalIndicator, local, system},
    layer::Layer,
    project::Project,
    table::{Column, Value},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path};

/// What people move between.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Places {
    Areas,
    /// Zones of a run's result.
    Run { run: i64, rank: i64 },
    /// Zones of a zoning that a study kept, such as `best`.
    Study { study: i64, kept: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wanted {
    /// Name of the set of flows.
    pub flows: String,
    /// Field with the people that rates are for.
    pub population: Option<String>,
    /// Fewest movers that connect two places.
    pub least: f64,
    pub places: Places,
}

/// Indicators and flows of areas or zones. Places are numbered from 0.
#[derive(Debug, Clone, Serialize)]
pub struct Migration {
    pub wanted: Wanted,
    /// Area ids, or numbers of zones from 1.
    pub names: Vec<String>,
    /// Place of each area.
    pub zone_of: Vec<u32>,
    /// For each place, the area that is closest to its middle.
    pub middle: Vec<u32>,
    pub system: Vec<Indicator>,
    pub local: Vec<LocalIndicator>,
    /// Areas for which the file has movers inside them.
    pub inside_areas: usize,
    /// Movers between places, the largest first.
    #[serde(skip)]
    pub flows: Vec<Flow>,
}

impl Migration {
    /// The largest flows, or the largest from and to one place, each with the
    /// movers the other way.
    pub fn largest(&self, most: usize, place: Option<u32>) -> Vec<(u32, u32, f64, f64)> {
        let there: HashMap<(u32, u32), f64> = self.flows.iter().map(|f| ((f.0, f.1), f.2)).collect();
        let wanted = self.flows.iter().filter(|f| place.is_none_or(|p| f.0 == p || f.1 == p));
        wanted.take(most).map(|f| (f.0, f.1, f.2, there.get(&(f.1, f.0)).copied().unwrap_or(0.0))).collect()
    }

    pub(crate) fn of_areas(&self) -> bool {
        self.wanted.places == Places::Areas
    }

    /// Movers inside each place, as the flows give them.
    pub(crate) fn inside(&self) -> Vec<f64> {
        let found = self.local.iter().find(|i| i.key == "L_IntFlow").expect("always worked out");
        found.values.iter().map(|v| v.unwrap_or(0.0)).collect()
    }

    fn population(&self) -> String {
        self.wanted.population.clone().unwrap_or_default()
    }
}

impl Project {
    pub fn migration(&self, wanted: &Wanted) -> Result<Migration, Error> {
        let layer = self.layer()?;
        let flows = self.flows(&wanted.flows)?;
        let people = wanted.population.as_deref().map(|field| layer.numbers(field)).transpose()?;
        let ground = Ground::new(&layer)?;
        let mut data = Data { least: wanted.least, ..Data::areas(&flows, &ground, people.as_deref()) };
        let zone_of = match &wanted.places {
            Places::Areas => None,
            Places::Run { run, rank } => Some(self.zoning(*run, *rank)?.into_iter().map(|(_, z)| z - 1).collect::<Vec<u32>>()),
            Places::Study { study, kept } => Some(self.study_zoning(*study, kept, 1)?),
        };
        let mut names = layer.ids.clone();
        if let Some(zone_of) = zone_of {
            data.zones = zone_of.iter().max().map_or(0, |z| *z as usize + 1);
            data.zone_of = zone_of;
            names = (1..=data.zones).map(|z| z.to_string()).collect();
        }
        let mut between: Vec<Flow> = data.pairs().into_iter().map(|((a, b), movers)| (a, b, movers)).collect();
        between.sort_by(|a, b| b.2.total_cmp(&a.2));
        let (mut system, local) = (system(&data), local(&data));
        if wanted.places == Places::Areas {
            system.iter_mut().for_each(|i| i.name = i.name.replace("zones", "areas"));
        }
        Ok(Migration {
            wanted: wanted.clone(),
            names,
            middle: middles(&ground, &data.zone_of, data.zones),
            zone_of: data.zone_of,
            system,
            local,
            inside_areas: flows.iter().filter(|f| f.0 == f.1).count(),
            flows: between,
        })
    }

    /// Saves the indicators of the whole map as a .csv table.
    pub fn export_system(&self, found: &Migration, path: &Path) -> Result<(), Error> {
        let rows = found.system.iter().map(|i| {
            [found.wanted.flows.clone(), found.population(), i.name.clone(), i.key.into(), cell(i.value), i.unit.into(), env!("CARGO_PKG_VERSION").into()]
        });
        self.write_table(path, ["Flows", "PopulationField", "Indicator", "ShortName", "Value", "Unit", "Version"], rows)
    }

    /// Saves the indicators of each area or zone: with a column for each in any
    /// format of zonings, or as a `long` .csv table with a row for each value.
    pub fn export_places(&self, found: &Migration, long: bool, path: &Path) -> Result<(), Error> {
        let id = if found.of_areas() { "AreaID" } else { "ZoneID" };
        if long {
            let rows = found.names.iter().enumerate().flat_map(|(place, name)| {
                found.local.iter().map(move |i| {
                    [name.clone(), found.wanted.flows.clone(), found.population(), i.name.into(), i.key.into(), cell(i.values[place]), i.unit.into(), env!("CARGO_PKG_VERSION").into()]
                })
            });
            return self.write_table(path, [id, "Flows", "PopulationField", "Indicator", "ShortName", "Value", "Unit", "Version"], rows);
        }
        self.check_not_a_source(path)?;
        let layer = self.layer()?;
        let same = |name: &str, text: String| Column { name: name.into(), values: vec![if text.is_empty() { Value::Missing } else { Value::Text(text) }; found.names.len()] };
        let ids = found.names.iter().map(|name| if found.of_areas() { Value::Text(name.clone()) } else { Value::Integer(name.parse().expect("zones have numbers")) });
        let mut columns = vec![Column { name: id.into(), values: ids.collect() }, same("Flows", found.wanted.flows.clone()), same("PopField", found.population())];
        for i in &found.local {
            columns.push(Column { name: i.key.into(), values: i.values.iter().map(|v| v.map_or(Value::Missing, Value::Number)).collect() });
        }
        let zones;
        let shapes = if found.of_areas() {
            &layer.shapes
        } else {
            zones = dissolve(&layer.shapes, &found.zone_of, found.names.len());
            &zones
        };
        Table { name: "migration", shapes, columns, crs: layer.crs.as_ref() }.write(path)
    }

    /// Saves flows between areas or zones as a .csv table, or as lines from
    /// origin to destination in a .geojson file. All of them, or only the
    /// largest, of the whole map or of one place.
    pub fn export_flows(&self, found: &Migration, most: Option<usize>, place: Option<u32>, path: &Path) -> Result<(), Error> {
        let flows = found.largest(most.unwrap_or(usize::MAX), place);
        let name = |place: u32| &found.names[place as usize];
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("geojson")) {
            let rows = flows.iter().map(|&(a, b, movers, _)| [name(a).clone(), name(b).clone(), movers.to_string()]);
            return self.write_table(path, ["origin", "destination", "movers"], rows);
        }
        self.check_not_a_source(path)?;
        let layer = self.layer()?;
        let points = points(&layer, &found.middle);
        let lines: Vec<_> = flows.iter().map(|f| vec![(points[f.0 as usize], points[f.1 as usize])]).collect();
        let properties = |i: usize| {
            let (a, b, movers, _) = flows[i];
            serde_json::json!({ "origin": name(a), "destination": name(b), "movers": movers }).to_string()
        };
        let (located, text) = display_lines(&layer, &lines, properties)?;
        if !located {
            return input("this map has no known coordinate system, which GeoJSON needs; save a .csv table instead");
        }
        Ok(fs::write(path, text)?)
    }

    pub(crate) fn write_table<const N: usize>(&self, path: &Path, header: [&str; N], rows: impl Iterator<Item = [String; N]>) -> Result<(), Error> {
        self.check_not_a_source(path)?;
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
            return input("this table can only be saved as a .csv file");
        }
        let bad = |e: csv::Error| Error::Input(format!("the CSV could not be written: {e}"));
        let mut writer = csv::Writer::from_writer(Vec::new());
        writer.write_record(header).map_err(bad)?;
        for row in rows {
            writer.write_record(&row).map_err(bad)?;
        }
        Ok(fs::write(path, writer.into_inner().expect("memory can be written"))?)
    }
}

/// Unknown values are left empty.
fn cell(value: Option<f64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

/// A point inside the middle area of each place.
fn points(layer: &Layer, middle: &[u32]) -> Vec<[f64; 2]> {
    middle.iter().map(|&a| inner_point(&layer.shapes[a as usize])).collect()
}

/// The area of each zone whose centre is closest to that of the zone. The
/// centre of a bent zone itself can lie outside it.
fn middles(ground: &Ground, zone_of: &[u32], zones: usize) -> Vec<u32> {
    let mut sums = vec![[0.0; 3]; zones];
    for (a, &z) in zone_of.iter().enumerate() {
        let ([x, y], size) = (ground.centres[a], ground.sizes[a]);
        let sum = &mut sums[z as usize];
        *sum = [sum[0] + size * x, sum[1] + size * y, sum[2] + size];
    }
    let mut best = vec![(f64::INFINITY, 0); zones];
    for (a, &z) in zone_of.iter().enumerate() {
        let ([x, y], [sx, sy, size]) = (ground.centres[a], sums[z as usize]);
        let gap = (x - sx / size).hypot(y - sy / size);
        if gap < best[z as usize].0 || best[z as usize].0.is_infinite() {
            best[z as usize] = (gap, a as u32);
        }
    }
    best.into_iter().map(|b| b.1).collect()
}
