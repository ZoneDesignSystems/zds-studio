//! Internal migration indicators, for the areas of a map or for zones made of
//! them. Definitions: Bell and others (2002), Rees and others (2017), Stillwell,
//! Daras and Bell (2018), and the IMAGE Studio manual (Daras 2014). Where the
//! manual's formulas have slips, docs/methods.md says what is used.

use crate::{
    crs::{Crs, definition},
    display::{Place, placer},
    error::{Error, input},
    flows::Flow,
    geometry::centroid,
    layer::Layer,
};
use std::collections::BTreeMap;

/// Mean radius of the Earth in km.
const EARTH: f64 = 6371.0088;

/// An indicator of the whole system. `None` means that the data cannot tell.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Indicator {
    /// Short name, as in the IMAGE Studio.
    pub key: &'static str,
    pub name: String,
    pub unit: &'static str,
    pub value: Option<f64>,
}

/// An indicator with a value for each zone.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LocalIndicator {
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub values: Vec<Option<f64>>,
}

/// Where areas are and how large, for distances of moves.
pub struct Ground {
    pub(crate) centres: Vec<[f64; 2]>,
    pub(crate) sizes: Vec<f64>,
    /// Centres are longitude and latitude, and not places on a plane.
    globe: bool,
    pub distance_unit: &'static str,
    pub area_unit: &'static str,
}

impl Ground {
    /// Distances are straight lines between centres of gravity on the map's own
    /// plane or, for longitude and latitude and for web maps, over the globe.
    pub fn new(layer: &Layer) -> Result<Self, Error> {
        let system = layer.crs.as_ref().and_then(|c| definition(u16::try_from(c.epsg?).ok()?)).map(|d| d.proj4);
        let degrees = layer.crs.as_ref().is_some_and(Crs::is_geographic);
        let globe = degrees || system.is_some_and(|d| d.contains("+proj=merc") || d.contains("+proj=webmerc"));
        if globe {
            let place = if degrees { Box::new(Some) as Place } else { placer(layer).1 };
            let mut ground = Self { centres: vec![], sizes: vec![], globe, distance_unit: "km", area_unit: "km²" };
            for shape in &layer.shapes {
                let turned: Option<Vec<Vec<Vec<[f64; 2]>>>> =
                    shape.iter().map(|p| p.iter().map(|ring| ring.iter().map(|&point| place(point)).collect()).collect()).collect();
                let Some(turned) = turned else { return input("the coordinates do not fit the map's coordinate system; choose the right one") };
                ground.centres.push(centroid(&turned).0);
                ground.sizes.push(turned.iter().flatten().map(|ring| area_on_globe(ring)).sum());
            }
            return Ok(ground);
        }
        let metres = layer.crs.as_ref().and_then(Crs::metres);
        let scale = metres.map_or(1.0, |m| m / 1000.0);
        let (centres, sizes) = layer.shapes.iter().map(centroid).map(|(c, a)| (c.map(|v| v * scale), a * scale * scale)).unzip();
        let (distance_unit, area_unit) = if metres.is_some() { ("km", "km²") } else { ("map units", "square map units") };
        Ok(Self { centres, sizes, globe, distance_unit, area_unit })
    }

    /// Distance of a move. Inside an area it is the radius of a circle of the
    /// same size, as in ASPIC by John Stillwell.
    pub fn distance(&self, a: u32, b: u32) -> f64 {
        let (a, b) = (a as usize, b as usize);
        if a == b {
            return (self.sizes[a] / std::f64::consts::PI).sqrt();
        }
        let ([ax, ay], [bx, by]) = (self.centres[a], self.centres[b]);
        if !self.globe {
            return (bx - ax).hypot(by - ay);
        }
        let (dx, dy) = ((bx - ax).to_radians(), (by - ay).to_radians());
        let h = (dy / 2.0).sin().powi(2) + ay.to_radians().cos() * by.to_radians().cos() * (dx / 2.0).sin().powi(2);
        2.0 * EARTH * h.sqrt().min(1.0).asin()
    }
}

/// Area of a ring of longitudes and latitudes in km², above 0 if it runs
/// counter-clockwise (Chamberlain and Duquette 2007).
fn area_on_globe(ring: &[[f64; 2]]) -> f64 {
    let part = |w: &[[f64; 2]]| (w[1][0] - w[0][0]).to_radians() * (2.0 + w[0][1].to_radians().sin() + w[1][1].to_radians().sin());
    -ring.windows(2).map(part).sum::<f64>() * EARTH * EARTH / 2.0
}

/// What indicators are worked out from.
pub struct Data<'a> {
    pub flows: &'a [Flow],
    pub ground: &'a Ground,
    /// People in each area, for rates.
    pub population: Option<&'a [f64]>,
    /// Zone of each area. Areas on their own are zones too: see [`Self::areas`].
    pub zone_of: Vec<u32>,
    pub zones: usize,
    /// Fewest movers that connect two zones.
    pub least: f64,
}

impl<'a> Data<'a> {
    /// Each area for itself.
    pub fn areas(flows: &'a [Flow], ground: &'a Ground, population: Option<&'a [f64]>) -> Self {
        let zones = ground.centres.len();
        Self { flows, ground, population, zone_of: (0..zones as u32).collect(), zones, least: 1.0 }
    }

    fn sums(&self, values: &[f64]) -> Vec<f64> {
        let mut sums = vec![0.0; self.zones];
        values.iter().zip(&self.zone_of).for_each(|(v, &z)| sums[z as usize] += v);
        sums
    }

    /// Movers between zones, for each pair that has any.
    pub fn pairs(&self) -> BTreeMap<(u32, u32), f64> {
        let mut pairs = BTreeMap::new();
        for &(a, b, movers) in self.flows {
            let (a, b) = (self.zone_of[a as usize], self.zone_of[b as usize]);
            if a != b {
                *pairs.entry((a, b)).or_default() += movers;
            }
        }
        pairs
    }

    /// Movers between and inside zones.
    fn table(&self) -> Table {
        let pairs = self.pairs();
        let mut inside = vec![0.0; self.zones];
        for &(a, b, movers) in self.flows {
            let (a, b) = (self.zone_of[a as usize], self.zone_of[b as usize]);
            if a == b {
                inside[a as usize] += movers;
            }
        }
        let (mut out, mut into) = (vec![vec![]; self.zones], vec![vec![]; self.zones]);
        for (&(a, b), &movers) in &pairs {
            out[a as usize].push(movers);
            into[b as usize].push(movers);
        }
        // Many tables leave out moves inside areas. Zones of several areas still
        // have those between their areas, but a zone of one area has nothing.
        if !self.flows.iter().any(|f| f.0 == f.1) {
            let mut members = vec![0; self.zones];
            self.zone_of.iter().for_each(|&z| members[z as usize] += 1);
            inside.iter_mut().zip(members).for_each(|(v, n)| if n < 2 { *v = f64::NAN });
        }
        Table { out, into, inside, all: pairs.into_values().collect() }
    }
}

struct Table {
    /// Movers from each zone to each other one, without zeros, and to it.
    out: Vec<Vec<f64>>,
    into: Vec<Vec<f64>>,
    /// Movers inside each zone; not a number if unknown.
    inside: Vec<f64>,
    /// Every flow between zones that has movers.
    all: Vec<f64>,
}

/// A list of flows with `count` places, of which those not listed have none.
struct Spread {
    sum: f64,
    mean: Option<f64>,
    median: Option<f64>,
    most: Option<f64>,
    least: Option<f64>,
    variation: Option<f64>,
    inequality: Option<f64>,
    theil: Option<f64>,
}

fn spread(flows: &[f64], count: usize) -> Spread {
    let sum: f64 = flows.iter().sum();
    let (n, empty) = (count as f64, count - flows.len());
    let some = |v: f64| (count > 0).then_some(v);
    let shares = |v: f64| (count > 0 && sum > 0.0).then_some(v);
    let mean = sum / n;
    let mut sorted = flows.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |i: usize| if i < empty { 0.0 } else { sorted[i - empty] };
    let squares: f64 = flows.iter().map(|v| (v - mean).powi(2)).sum::<f64>() + empty as f64 * mean * mean;
    let gaps: f64 = flows.iter().map(|v| (v / sum - 1.0 / n).abs()).sum::<f64>() + empty as f64 / n;
    Spread {
        sum,
        mean: some(mean),
        median: (count > 0).then(|| (at((count - 1) / 2) + at(count / 2)) / 2.0),
        most: (count > 0).then(|| at(count - 1)),
        least: (count > 0).then(|| at(0)),
        variation: shares((squares / n).sqrt() / mean),
        inequality: shares(0.5 * gaps),
        theil: shares(flows.iter().map(|v| v / sum).map(|p| p * (p * n).ln()).sum()),
    }
}

/// Distances with the number of people who moved so far.
#[derive(Default, Clone)]
struct Moves(Vec<(f64, f64)>);

impl Moves {
    fn mean(&self) -> Option<f64> {
        let movers: f64 = self.0.iter().map(|m| m.1).sum();
        (movers > 0.0).then(|| self.0.iter().map(|(d, m)| d * m).sum::<f64>() / movers)
    }

    /// The distance that half of the people moved less than.
    fn median(&self) -> Option<f64> {
        let mut moves = self.0.clone();
        moves.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = moves.iter().map(|m| m.1).sum::<f64>() / 2.0;
        let mut passed = 0.0;
        for (i, (distance, movers)) in moves.iter().enumerate() {
            passed += movers;
            if passed > half {
                return Some(*distance);
            }
            if passed == half && half > 0.0 {
                return Some((distance + moves.get(i + 1).map_or(*distance, |next| next.0)) / 2.0);
            }
        }
        // Rounding of the sums can leave the last one a hair short.
        moves.last().map(|m| m.0)
    }

    fn with(mut self, other: &Self) -> Self {
        self.0.extend(&other.0);
        self
    }
}

const PER_100: &str = "per 100 people";

/// The indicators of the whole system.
pub fn system(data: &Data) -> Vec<Indicator> {
    let table = data.table();
    let flows = spread(&table.all, data.zones * data.zones.saturating_sub(1));
    let sum = |lists: &[Vec<f64>]| lists.iter().map(|l| l.iter().sum()).collect::<Vec<f64>>();
    let (out, into) = (sum(&table.out), sum(&table.into));
    let net: f64 = out.iter().zip(&into).map(|(o, d)| (d - o).abs()).sum();
    let people = data.population.map(|p| p.iter().sum::<f64>());
    let rate = |v: f64| people.filter(|p| *p > 0.0).map(|p| 100.0 * v / p);
    let size: f64 = data.ground.sizes.iter().sum();
    let (mut between, mut within) = (Moves::default(), Moves::default());
    for &(a, b, movers) in data.flows {
        let kind = if data.zone_of[a as usize] == data.zone_of[b as usize] { &mut within } else { &mut between };
        kind.0.push((data.ground.distance(a, b), movers));
    }
    // Without moves inside, those between zones are not all moves.
    let all = if within.0.is_empty() { Moves::default() } else { between.clone().with(&within) };
    let pairs = data.zones * data.zones.saturating_sub(1);
    let connected = table.all.iter().filter(|&&v| v >= data.least).count();
    // Each zone counts the same here, however large, so this depends on the zones.
    let mean_density = data.population.and_then(|p| {
        let each: Vec<f64> = data.sums(p).iter().zip(data.sums(&data.ground.sizes)).filter(|(_, size)| *size > 0.0).map(|(p, size)| p / size).collect();
        (!each.is_empty()).then(|| each.iter().sum::<f64>() / each.len() as f64)
    });
    let (km, km2) = (data.ground.distance_unit, data.ground.area_unit);
    let density = if km == "km" { "people per km²" } else { "people per square map unit" };
    let one = |key, name: &str, unit, value| Indicator { key, name: name.into(), unit, value };
    vec![
        one("G_Pop", "Population", "people", people),
        one("G_Area", "Area", km2, Some(size)),
        one("G_PopD", "Population density", density, people.filter(|_| size > 0.0).map(|p| p / size)),
        one("G_MeanPopD", "Mean population density of zones", density, mean_density),
        one("G_TFlows", "Movers between zones", "movers", Some(flows.sum)),
        one("G_MeanMF", "Mean flow", "movers", flows.mean),
        one("G_MedMF", "Median flow", "movers", flows.median),
        one("G_MaxMF", "Largest flow", "movers", flows.most),
        one("G_MinMF", "Smallest flow", "movers", flows.least),
        one("G_CMI", "Crude migration intensity", PER_100, rate(flows.sum)),
        one("G_NM", "Aggregate net migration", "movers", Some(net)),
        one("G_NMR", "Aggregate net migration rate", PER_100, rate(net / 2.0)),
        one("G_MEI", "Migration effectiveness index", "%", (flows.sum > 0.0).then(|| 100.0 * net / (2.0 * flows.sum))),
        one("G_MeanMDBetween", "Mean distance of moves between zones", km, between.mean()),
        one("G_MeanMDWithin", "Mean distance of moves within zones", km, within.mean()),
        one("G_MeanMDAll", "Mean distance of all moves", km, all.mean()),
        one("G_MedMDBetween", "Median distance of moves between zones", km, between.median()),
        one("G_MedMDWithin", "Median distance of moves within zones", km, within.median()),
        one("G_MedMDAll", "Median distance of all moves", km, all.median()),
        one("G_CoV", "Coefficient of variation", "", flows.variation),
        one("G_IoC", "Index of connectivity", "%", (pairs > 0).then(|| 100.0 * connected as f64 / pairs as f64)),
        one("G_IoI", "Index of inequality", "0 to 1", flows.inequality),
        one("G_Theil", "Theil index", "", flows.theil),
    ]
}

/// The indicators of each zone. Flows inside a zone count only in the flow
/// inside and in churn.
pub fn local(data: &Data) -> Vec<LocalIndicator> {
    let table = data.table();
    let others = data.zones.saturating_sub(1);
    let out: Vec<Spread> = table.out.iter().map(|f| spread(f, others)).collect();
    let into: Vec<Spread> = table.into.iter().map(|f| spread(f, others)).collect();
    let people = data.population.map(|p| data.sums(p));
    let size = data.sums(&data.ground.sizes);
    let (mut far_in, mut far_out) = (vec![Moves::default(); data.zones], vec![Moves::default(); data.zones]);
    for &(a, b, movers) in data.flows {
        let (from, to) = (data.zone_of[a as usize] as usize, data.zone_of[b as usize] as usize);
        if from != to {
            let distance = data.ground.distance(a, b);
            far_out[from].0.push((distance, movers));
            far_in[to].0.push((distance, movers));
        }
    }
    let connected = |z: usize| table.out[z].iter().chain(&table.into[z]).filter(|&&v| v >= data.least).count() as f64;
    let inside = |z: usize| Some(table.inside[z]).filter(|v| !v.is_nan());
    let net = |z: usize| into[z].sum - out[z].sum;
    let turnover = |z: usize| into[z].sum + out[z].sum;
    let churn = |z: usize| inside(z).map(|v| v + turnover(z));
    let person = |z: usize| people.as_ref().map(|p| p[z]);
    let rate = |z: usize, v: Option<f64>| Some(100.0 * v? / person(z).filter(|p| *p > 0.0)?);
    let km = data.ground.distance_unit;
    let density = if km == "km" { "people per km²" } else { "people per square map unit" };
    let each = |key, name, unit, value: &dyn Fn(usize) -> Option<f64>| LocalIndicator { key, name, unit, values: (0..data.zones).map(value).collect() };
    vec![
        each("L_Pop", "Population", "people", &person),
        each("L_PopD", "Population density", density, &|z| person(z).filter(|_| size[z] > 0.0).map(|p| p / size[z])),
        each("L_Area", "Area", data.ground.area_unit, &|z| Some(size[z])),
        each("L_IntFlow", "Movers inside", "movers", &inside),
        each("L_IntRate", "Rate of moves inside", PER_100, &|z| rate(z, inside(z))),
        each("L_MeanInMF", "Mean inflow", "movers", &|z| into[z].mean),
        each("L_MedInMF", "Median inflow", "movers", &|z| into[z].median),
        each("L_MaxInMF", "Largest inflow", "movers", &|z| into[z].most),
        each("L_MeanOutMF", "Mean outflow", "movers", &|z| out[z].mean),
        each("L_MedOutMF", "Median outflow", "movers", &|z| out[z].median),
        each("L_MaxOutMF", "Largest outflow", "movers", &|z| out[z].most),
        each("L_NMB", "Net migration", "movers", &|z| Some(net(z))),
        each("L_NMR", "Net migration rate", PER_100, &|z| rate(z, Some(net(z)))),
        each("L_Turn", "Turnover", "movers", &|z| Some(turnover(z))),
        each("L_TurnR", "Turnover rate", PER_100, &|z| rate(z, Some(turnover(z)))),
        each("L_Churn", "Churn", "movers", &churn),
        each("L_ChurnR", "Churn rate", PER_100, &|z| rate(z, churn(z))),
        each("L_MEI", "Migration effectiveness", "%", &|z| (turnover(z) > 0.0).then(|| 100.0 * net(z) / turnover(z))),
        each("L_CoVi", "Coefficient of variation of outflows", "", &|z| out[z].variation),
        each("L_CoVj", "Coefficient of variation of inflows", "", &|z| into[z].variation),
        each("L_IMIi", "Inequality of outflows", "0 to 1", &|z| out[z].inequality),
        each("L_IMIj", "Inequality of inflows", "0 to 1", &|z| into[z].inequality),
        each("L_IoC", "Index of connectivity", "%", &|z| (others > 0).then(|| 100.0 * connected(z) / (2 * others) as f64)),
        each("L_InFlows", "Inflow", "movers", &|z| Some(into[z].sum)),
        each("L_InR", "Inflow rate", PER_100, &|z| rate(z, Some(into[z].sum))),
        each("L_InMeanMD", "Mean distance of inflow", km, &|z| far_in[z].mean()),
        each("L_InMedMD", "Median distance of inflow", km, &|z| far_in[z].median()),
        each("L_OutFlows", "Outflow", "movers", &|z| Some(out[z].sum)),
        each("L_OutR", "Outflow rate", PER_100, &|z| rate(z, Some(out[z].sum))),
        each("L_OutMeanMD", "Mean distance of outflow", km, &|z| far_out[z].mean()),
        each("L_OutMedMD", "Median distance of outflow", km, &|z| far_out[z].median()),
    ]
}
