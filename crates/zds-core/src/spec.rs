//! The full description of a zone design, as saved with every run.

use crate::{
    contiguity::{Rule, build_graph, link_islands},
    error::{Error, input},
    graph::Graph,
    layer::Layer,
    objective::Objective,
    search::Settings,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedSpec")]
pub struct Spec {
    pub criteria: Vec<Criterion>,
    pub zones: usize,
    pub compactness: f64,
    pub runs: usize,
    pub seed: u64,
    pub max_sweeps: usize,
    pub contiguity: ContiguitySpec,
    /// Name of the graphics card that does the search; `None` is the CPU.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphics_card: Option<String>,
    /// Improve the best starts further. Off in settings saved before it existed.
    pub annealing: bool,
    /// Solve small groups of neighbouring zones exactly. Off in older settings too.
    pub exact_groups: bool,
    /// Fewest areas in a zone. Settings saved before it existed have 1, no limit.
    pub fewest: usize,
    /// Weigh goals by how much each can gain. Off in settings saved before it
    /// existed, so that their results can be made and judged as they were.
    pub balance: bool,
}

/// One thing the zones should achieve, and how much it counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Criterion {
    #[serde(flatten)]
    pub aim: Aim,
    /// Relative to the other criteria; only proportions matter.
    pub weight: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "aim", rename_all = "kebab-case")]
pub enum Aim {
    /// Zones have equal totals of a field.
    EqualTotals {
        field: String,
        /// Square the gaps, so that large ones count for more.
        squared: bool,
    },
    /// Areas within a zone have similar values.
    SimilarValues {
        field: String,
        /// Divide by this field first, turning counts into rates.
        per: Option<String>,
        /// Take logarithms, for fields with a few very large values.
        log: bool,
    },
    /// Areas within a zone have similar rates, allowing for the play of chance
    /// in counts such as deaths.
    SimilarRates { cases: String, population: String, chi_square: bool },
    /// People who move stay in the zone, as in travel-to-work areas.
    MovesInside {
        /// Name of a set of flows.
        flows: String,
        /// Count only what exceeds the moves that zones of their size would
        /// keep by chance. Without it, one zone tends to take everything.
        beyond_chance: bool,
    },
}

impl Aim {
    /// Name of the flows used.
    pub fn flows(&self) -> Option<&str> {
        if let Aim::MovesInside { flows, .. } = self { Some(flows) } else { None }
    }

    /// Names of the fields used.
    pub fn fields(&self) -> Vec<&str> {
        match self {
            Aim::EqualTotals { field, .. } => vec![field],
            Aim::SimilarValues { field, per, .. } => std::iter::once(field).chain(per).map(String::as_str).collect(),
            Aim::SimilarRates { cases, population, .. } => vec![cases, population],
            Aim::MovesInside { .. } => vec![],
        }
    }
}

impl std::fmt::Display for Aim {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Aim::EqualTotals { field, .. } => write!(f, "Equal {field}"),
            Aim::SimilarValues { field, per, log } => {
                let value = per.as_ref().map_or_else(|| field.clone(), |per| format!("{field} per {per}"));
                if *log { write!(f, "Similar {value} (log)") } else { write!(f, "Similar {value}") }
            }
            Aim::SimilarRates { cases, population, .. } => write!(f, "Similar rate of {cases} per {population}"),
            Aim::MovesInside { flows, .. } => write!(f, "Keep the moves of {flows} inside"),
        }
    }
}

/// Settings as found in a project, including those saved before criteria
/// replaced the single goal.
#[derive(Deserialize)]
struct SavedSpec {
    #[serde(default)]
    criteria: Vec<Criterion>,
    goal: Option<OldGoal>,
    zones: usize,
    compactness: f64,
    runs: usize,
    seed: u64,
    max_sweeps: usize,
    contiguity: ContiguitySpec,
    graphics_card: Option<String>,
    #[serde(default)]
    annealing: bool,
    #[serde(default)]
    exact_groups: bool,
    #[serde(default = "no_limit")]
    fewest: usize,
    #[serde(default)]
    balance: bool,
}

fn no_limit() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(tag = "objective", rename_all = "kebab-case")]
enum OldGoal {
    Equality { size: String },
    EqualitySquared { size: String },
    Homogeneity { variables: Vec<String> },
    Deviance { cases: String, population: String },
    ChiSquare { cases: String, population: String },
}

impl From<SavedSpec> for Spec {
    fn from(saved: SavedSpec) -> Self {
        let aims = match saved.goal {
            None => vec![],
            Some(OldGoal::Equality { size }) => vec![Aim::EqualTotals { field: size, squared: false }],
            Some(OldGoal::EqualitySquared { size }) => vec![Aim::EqualTotals { field: size, squared: true }],
            Some(OldGoal::Homogeneity { variables }) => {
                variables.into_iter().map(|field| Aim::SimilarValues { field, per: None, log: false }).collect()
            }
            Some(OldGoal::Deviance { cases, population }) => {
                vec![Aim::SimilarRates { cases, population, chi_square: false }]
            }
            Some(OldGoal::ChiSquare { cases, population }) => {
                vec![Aim::SimilarRates { cases, population, chi_square: true }]
            }
        };
        let old = aims.into_iter().map(|aim| Criterion { aim, weight: 1.0 });
        Self {
            criteria: saved.criteria.into_iter().chain(old).collect(),
            zones: saved.zones,
            compactness: saved.compactness,
            runs: saved.runs,
            seed: saved.seed,
            max_sweeps: saved.max_sweeps,
            contiguity: saved.contiguity,
            graphics_card: saved.graphics_card,
            annealing: saved.annealing,
            exact_groups: saved.exact_groups,
            fewest: saved.fewest,
            balance: saved.balance,
        }
    }
}

/// Changes made by hand to which areas count as neighbours, as pairs of area ids.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkEdits {
    #[serde(default)]
    pub linked: Vec<(String, String)>,
    #[serde(default)]
    pub unlinked: Vec<(String, String)>,
}

impl LinkEdits {
    pub fn is_empty(&self) -> bool {
        self.linked.is_empty() && self.unlinked.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContiguitySpec {
    pub rule: Rule,
    /// Distance under which positions count as equal; `None` picks one.
    pub tolerance: Option<f64>,
    /// Link pieces of the map that are still separate after the edits below.
    pub link_islands: bool,
    /// Left out when empty, so settings saved before edits existed stay the same.
    #[serde(default, skip_serializing_if = "LinkEdits::is_empty")]
    pub edits: LinkEdits,
}

/// Pairs of units joined although they share no border, lower number first.
pub type Links = Vec<(u32, u32)>;

impl ContiguitySpec {
    pub fn build(&self, layer: &Layer) -> Result<(Graph, Links), Error> {
        if self.tolerance.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
            return input("tolerance must be greater than zero");
        }
        let rings = layer.rings();
        let graph = build_graph(&rings, self.rule, self.tolerance)?;
        self.link(graph, layer)
    }

    /// Adds and removes links in the graph of borders. Links by hand come first,
    /// so islands are only linked where those leave a gap, and removing comes
    /// last, so nothing brings a removed link back.
    pub(crate) fn link(&self, borders: Graph, layer: &Layer) -> Result<(Graph, Links), Error> {
        if !self.link_islands && self.edits.is_empty() {
            return Ok((borders, Links::new()));
        }
        let (linked, unlinked) = (places(layer, &self.edits.linked)?, places(layer, &self.edits.unlinked)?);
        let mut links: Links = linked.into_iter().filter(|&(a, b)| !borders.has_edge(a, b)).collect();
        let mut graph = Graph::from_edges(borders.len(), borders.edges().chain(links.iter().map(|&(a, b)| (a, b, 0.0))));
        if self.link_islands && graph.components().len() > 1 {
            let (whole, added) = link_islands(&graph, &layer.rings());
            graph = whole;
            links.extend(added.into_iter().map(|(a, b)| (a.min(b), a.max(b))));
        }
        if !unlinked.is_empty() {
            let gone: HashSet<_> = unlinked.into_iter().collect();
            graph = Graph::from_edges(graph.len(), graph.edges().filter(|&(a, b, _)| !gone.contains(&(a, b))));
            links.retain(|pair| !gone.contains(pair));
        }
        Ok((graph, links))
    }
}

/// Finds the units of pairs of ids. The lower number comes first.
fn places(layer: &Layer, pairs: &[(String, String)]) -> Result<Links, Error> {
    if pairs.is_empty() {
        return Ok(Links::new());
    }
    let place: HashMap<&str, u32> = (0..).zip(&layer.ids).map(|(i, id)| (id.as_str(), i)).collect();
    let find = |id: &str| place.get(id).copied().ok_or_else(|| Error::Input(format!("a link names area {id}, which is not on the map")));
    pairs
        .iter()
        .map(|(a, b)| {
            let (a, b) = (find(a)?, find(b)?);
            if a == b { input("an area cannot be linked to itself") } else { Ok((a.min(b), a.max(b))) }
        })
        .collect()
}

impl Spec {
    pub fn settings(&self) -> Settings {
        Settings {
            zones: self.zones,
            runs: self.runs,
            seed: self.seed,
            compactness: self.compactness,
            max_sweeps: self.max_sweeps,
            gpu: self.graphics_card.is_some(),
            annealing: self.annealing,
            exact_groups: self.exact_groups,
            fewest: self.fewest,
            balance: self.balance,
        }
    }

    pub fn objective(&self, layer: &Layer) -> Result<Objective, Error> {
        if self.zones == 0 {
            return input("at least one zone is needed");
        }
        let n = |name: &str| layer.numbers(name);
        let goals = self.criteria.iter().map(|c| {
            let goal = match &c.aim {
                Aim::EqualTotals { field, squared: false } => Objective::equality_absolute(&n(field)?, self.zones),
                Aim::EqualTotals { field, squared: true } => Objective::equality_squared(&n(field)?, self.zones),
                Aim::SimilarValues { field, per, log } => {
                    let values = similar_values(layer, field, per.as_deref(), *log)?;
                    Objective::homogeneity(&[values])
                        .map_err(|_| Error::Input(format!("{field} has the same value everywhere, so it cannot guide the zones")))
                }
                Aim::SimilarRates { cases, population, chi_square: false } => {
                    Objective::deviance(&n(cases)?, &n(population)?)
                }
                Aim::SimilarRates { cases, population, chi_square: true } => {
                    Objective::chi_square(&n(cases)?, &n(population)?)
                }
                Aim::MovesInside { flows, beyond_chance } => {
                    let Some((_, found)) = layer.flows.iter().find(|f| f.0 == *flows) else {
                        return input(format!("there are no flows called {flows}; add them to a project first"));
                    };
                    Objective::moves(layer.len(), found, *beyond_chance)
                }
            };
            Ok((goal?, c.weight))
        });
        Objective::weighted(goals.collect::<Result<_, Error>>()?)
    }
}

/// The values a "similar values" criterion compares, before standardising.
pub(crate) fn similar_values(layer: &Layer, field: &str, per: Option<&str>, log: bool) -> Result<Vec<f64>, Error> {
    let mut values = layer.numbers(field)?;
    if let Some(per) = per {
        for ((value, base), id) in values.iter_mut().zip(layer.numbers(per)?).zip(&layer.ids) {
            if base <= 0.0 {
                return input(format!("{field} cannot be divided by {per}, which is not above zero in unit {id}"));
            }
            *value /= base;
        }
    }
    if log {
        if let Some(i) = values.iter().position(|&v| v < 0.0) {
            return input(format!("{field} is negative in unit {}, so it has no logarithm", layer.ids[i]));
        }
        // Zeros are placed at half the smallest value above zero.
        let smallest = values.iter().copied().filter(|&v| v > 0.0).fold(f64::INFINITY, f64::min);
        values.iter_mut().for_each(|v| *v = if *v > 0.0 { v.ln() } else { (smallest / 2.0).ln() });
    }
    Ok(values)
}

/// Things worth knowing about a choice of criteria. Numbers are positions in
/// the list.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Advice {
    /// Criteria that largely repeat each other, with their correlation.
    pub overlaps: Vec<(usize, usize, f64)>,
    /// Criteria ruled by a few very large values, where logarithms would help.
    pub skewed: Vec<usize>,
}

/// Looks for overlapping and skewed criteria. Criteria that cannot be used yet
/// are passed over.
pub fn advise(layer: &Layer, criteria: &[Criterion]) -> Advice {
    const OVERLAP: f64 = 0.8;
    const SKEW: f64 = 2.0;
    // Totals are compared with totals, and values or rates with each other.
    let columns: Vec<Option<(bool, Vec<f64>)>> = criteria
        .iter()
        .map(|c| match &c.aim {
            Aim::EqualTotals { field, .. } => Some((true, layer.numbers(field).ok()?)),
            Aim::SimilarValues { field, per, log } => {
                Some((false, similar_values(layer, field, per.as_deref(), *log).ok()?))
            }
            Aim::SimilarRates { cases, population, .. } => {
                Some((false, similar_values(layer, cases, Some(population), false).ok()?))
            }
            Aim::MovesInside { .. } => None,
        })
        .collect();
    let mut advice = Advice::default();
    for (i, a) in columns.iter().enumerate() {
        let Some((group, a)) = a else { continue };
        for (j, b) in columns.iter().enumerate().skip(i + 1) {
            if let Some((other, b)) = b
                && group == other
            {
                let r = correlation(a, b);
                if r.abs() >= OVERLAP {
                    advice.overlaps.push((i, j, r));
                }
            }
        }
        if matches!(criteria[i].aim, Aim::SimilarValues { log: false, .. })
            && a.iter().all(|&v| v >= 0.0)
            && skewness(a) > SKEW
        {
            advice.skewed.push(i);
        }
    }
    advice
}

fn centred(values: &[f64]) -> Vec<f64> {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    values.iter().map(|v| v - mean).collect()
}

fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let (a, b) = (centred(a), centred(b));
    let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
    let size = (dot(&a, &a) * dot(&b, &b)).sqrt();
    if size > 0.0 { dot(&a, &b) / size } else { 0.0 }
}

fn skewness(values: &[f64]) -> f64 {
    let (d, n) = (centred(values), values.len() as f64);
    let variance = d.iter().map(|v| v * v).sum::<f64>() / n;
    if variance > 0.0 { d.iter().map(|v| v.powi(3)).sum::<f64>() / n / variance.powf(1.5) } else { 0.0 }
}
