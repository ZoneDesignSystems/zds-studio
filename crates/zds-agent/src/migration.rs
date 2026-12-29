//! Migration: indicators, the distance model, and the effect of scale.

use crate::{Answer, Workshop, files::clip, input, panel::Sight, plain_name, short};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use zds_core::{
    ContiguitySpec, Control, Error, Layer, Project,
    flows::FlowSet,
    interaction::{Decay, ModelSpec},
    indicators::LocalIndicator,
    migration::{Migration, Places, Wanted},
    scales::{Compared, ScaleSpec},
};

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum DistanceModel {
    Power,
    Exponential,
}

impl DistanceModel {
    fn spec(self, inside: Option<bool>, likely: Option<bool>) -> ModelSpec {
        let decay = match self {
            Self::Power => Decay::Power,
            Self::Exponential => Decay::Exponential,
        };
        ModelSpec { decay, inside: inside.unwrap_or(false), likely: likely.unwrap_or(false) }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MeasureMigration {
    /// Name of the project.
    project: String,
    /// Name of the flows, if there are several.
    flows: Option<String>,
    /// Field with the population, for rates. The one chosen with the flows, if left out.
    population: Option<String>,
    /// List this for each area or zone: Net migration (lowest = lost most), Net migration rate, Outflow rate, Inflow.
    indicator: Option<String>,
    /// Measure moves between the zones of this run, not between areas.
    run: Option<i64>,
    /// Which result of the run. 1, the best, if left out.
    result: Option<i64>,
    /// Also fit how moves fall with distance: power is distance^-beta, exponential is exp(-beta × distance).
    distance_model: Option<DistanceModel>,
    /// Take the statistically most likely beta, not the one that gives the mean distance moved.
    most_likely_beta: Option<bool>,
    /// Let the distance model include moves inside places, if the flows have them.
    model_inside: Option<bool>,
    /// Also save the indicators as CSV files.
    #[serde(default)]
    save: bool,
}

/// The flows to use, and the fewest movers that connect two places: as in the
/// app's Migration panel where nothing else is said.
fn flows(workshop: &Workshop, project: &Project, chosen: Option<String>) -> Result<(FlowSet, f64), Error> {
    let mut sets = project.flow_sets()?;
    if sets.is_empty() {
        return input("this project has no flows, so migration cannot be measured; zones can still be designed from its fields");
    }
    let panel = workshop.moves(project);
    let least = panel.as_ref().map_or(1.0, |p| p.least);
    let names = sets.iter().map(|s| &s.name[..]).collect::<Vec<_>>().join(", ");
    let name = match chosen.or(panel.map(|p| p.flows)) {
        Some(name) => name,
        None if sets.len() == 1 => sets[0].name.clone(),
        None => return input(format!("say which flows: {names}")),
    };
    match sets.iter().position(|s| s.name == name) {
        Some(at) => Ok((sets.swap_remove(at), least)),
        None => input(format!("there are no flows called {name}; there are {names}")),
    }
}

/// Finds an indicator of places by its name or key.
fn indicator<'a>(found: &'a Migration, wanted: &str) -> Result<&'a LocalIndicator, Error> {
    let wanted = wanted.trim();
    let same = |i: &&LocalIndicator| i.name.eq_ignore_ascii_case(wanted) || i.key.eq_ignore_ascii_case(wanted);
    match found.local.iter().find(same) {
        Some(i) => Ok(i),
        None => input(format!("there is no indicator \"{wanted}\" for each place; there are {}", found.local.iter().map(|i| i.name).collect::<Vec<_>>().join(", "))),
    }
}

/// Names for the areas of a map whose ids say little, from its first field of names.
pub(crate) fn titles(layer: &Layer) -> Option<Vec<String>> {
    layer.columns.iter().find_map(|c| {
        let names: Vec<String> = c.values.iter().map(|v| v.text().unwrap_or_default().trim().to_owned()).collect();
        let different: HashSet<&String> = names.iter().collect();
        let words = names.iter().filter(|n| n.chars().filter(|c| c.is_alphabetic()).count() >= 3).count();
        (names != layer.ids && different.len() * 10 >= names.len() * 9 && words * 10 >= names.len() * 9).then_some(names)
    })
}

/// An indicator for every place, or the highest and lowest of many.
fn by_place(i: &LocalIndicator, name: &dyn Fn(usize) -> String) -> Value {
    let mut known: Vec<(usize, f64)> = i.values.iter().enumerate().filter_map(|(p, v)| Some((p, (*v)?))).collect();
    known.sort_by(|a, b| b.1.total_cmp(&a.1));
    let list = |part: &[(usize, f64)]| part.iter().map(|(p, v)| json!([name(*p), short(*v)])).collect::<Vec<_>>();
    let mut answer = json!({ "indicator": i.name, "unit": i.unit });
    if known.len() <= 40 {
        answer["from_highest"] = list(&known).into();
    } else {
        answer["highest"] = list(&known[..10]).into();
        answer["lowest"] = list(&known[known.len() - 10..]).into();
    }
    if known.len() < i.values.len() {
        answer["places_without_data"] = (i.values.len() - known.len()).into();
    }
    answer
}

pub(crate) fn measure_migration(workshop: &Workshop, a: MeasureMigration, control: &Control) -> Answer {
    let project = workshop.look(&a.project)?;
    let (set, least) = flows(workshop, &project, a.flows)?;
    let population = a.population.or(set.options.population);
    let places = a.run.map_or(Places::Areas, |run| Places::Run { run, rank: a.result.unwrap_or(1) });
    let found = project.migration(&Wanted { flows: set.name, population, least, places })?;
    let chosen = a.indicator.as_deref().map(|i| indicator(&found, i)).transpose()?;
    let titles = if a.run.is_none() { titles(&project.layer()?) } else { None };
    let name = |p: usize| match &titles {
        Some(titles) => clip(&format!("{} ({})", titles[p], found.names[p])),
        None if a.run.is_some() => format!("zone {}", found.names[p]),
        None => clip(&found.names[p]),
    };
    let mut answer = json!({
        "between": if a.run.is_some() { "zones" } else { "areas" },
        "places": found.names.len(),
        "indicators": found.system.iter().filter_map(|i| Some(json!({ "name": i.name, "value": short(i.value?), "unit": i.unit }))).collect::<Vec<_>>(),
        "largest_flows": found.largest(10, None).into_iter().map(|(from, to, there, back)| json!({
            "from": name(from as usize), "to": name(to as usize), "moved": short(there), "moved_back": short(back),
        })).collect::<Vec<_>>(),
        "rates_are_for": found.wanted.population,
    });
    if found.inside_areas < found.zone_of.len() {
        answer["note"] = format!("Moves that begin and end in the same area are known for {} of {} areas only. Moves between areas are not affected.", found.inside_areas, found.zone_of.len()).into();
    }
    if let Some(i) = chosen {
        answer["by_place"] = by_place(i, &name);
        // One direction alone is easily taken for who lost or gained people.
        let whole = [("L_OutFlows", "L_NMB"), ("L_InFlows", "L_NMB"), ("L_OutR", "L_NMR"), ("L_InR", "L_NMR")].iter().find(|w| w.0 == i.key);
        if let Some(net) = whole.and_then(|w| found.local.iter().find(|l| l.key == w.1)) {
            answer["by_place"]["note"] = format!("{} counts one direction only. Who lost or gained people, in and out taken together, is in net_by_place: the lowest lost most.", i.name).into();
            answer["net_by_place"] = by_place(net, &name);
        }
    }
    if let Some(kind) = a.distance_model {
        let m = project.interaction(&found, kind.spec(a.model_inside, a.most_likely_beta), control)?;
        answer["distance_model"] = json!({
            "beta": short(m.beta), "r_squared": short(m.r_squared), "misplaced_movers_percent": short(m.dissimilarity),
            "mean_distance_moved": short(m.observed_distance), "distance_unit": m.distance_unit,
        });
    }
    if a.save {
        let stem: String = project.path().file_stem().unwrap_or_default().to_string_lossy().chars().take(50).collect();
        let stem = format!("{} migration{}", plain_name(&stem).unwrap_or("project"), a.run.map_or(String::new(), |r| format!(" run {r}")));
        let whole = workshop.new_file(&format!("{stem} system"), "csv")?;
        project.export_system(&found, &whole)?;
        let each = workshop.new_file(&format!("{stem} places"), "csv")?;
        project.export_places(&found, false, &each)?;
        answer["saved"] = json!([whole, each]);
    }
    workshop.saw(Sight { project: project.path().to_owned(), flows: found.wanted.flows.clone(), places: found.wanted.places.clone(), indicator: chosen.map(|i| i.key.to_string()) });
    Ok(answer)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompareScales {
    /// Name of the project.
    project: String,
    /// Name of the flows.
    flows: Option<String>,
    /// Field with the population, for rates. The one chosen with the flows, if left out.
    population: Option<String>,
    /// Compare all results of these runs, which differ in their number of zones, and not random zonings.
    runs: Option<Vec<i64>>,
    /// Fewest zones. 10 if left out.
    from: Option<usize>,
    /// Most zones. The number of areas, if left out.
    to: Option<usize>,
    /// Step from one number of zones to the next. If left out, about 20 are tried.
    step: Option<usize>,
    /// Random zonings for each number of zones. 100 if left out.
    zonings: Option<usize>,
    /// Also fit a distance model to every zoning. Much slower.
    distance_model: Option<DistanceModel>,
}

pub(crate) fn compare_scales(workshop: &Workshop, a: CompareScales, control: &Control) -> Answer {
    let _turn = workshop.turn();
    let mut project = workshop.change(&a.project)?;
    let (set, least) = flows(workshop, &project, a.flows)?;
    let population = a.population.or(set.options.population);
    let areas = project.layer()?.len();
    let (from, to) = (a.from.unwrap_or(10.min(areas)), a.to.unwrap_or(areas));
    let step = a.step.unwrap_or_else(|| to.saturating_sub(from).div_ceil(20)).max(1);
    let contiguity = ContiguitySpec { link_islands: true, edits: project.link_edits()?, ..Default::default() };
    let random = a.runs.is_none();
    let compared = match a.runs {
        Some(_) if a.from.or(a.to).or(a.step).or(a.zonings).is_some() => return input("from, to, step and zonings are for random zonings; leave them out with runs"),
        Some(runs) => Compared::Runs { runs },
        None => Compared::Random { contiguity, from, to, step, each: a.zonings.unwrap_or(100), seed: 1 },
    };
    let spec = ScaleSpec { flows: set.name, population, least, model: a.distance_model.map(|m| m.spec(None, None)), compared };
    let id = project.compare_scales(&spec, control)?;
    let Some(found) = project.scales()?.into_iter().find(|s| s.id == id) else { return input("the comparison was not stored") };
    // The indicators that matter most for scale.
    let shown: Vec<Value> = ["G_CMI", "G_MEI", "G_NMR", "G_MeanMDBetween", "Beta"].iter()
        .filter_map(|key| found.indicators.iter().find(|i| i.key == *key && i.spreads.iter().any(|s| s.defined > 0)))
        .map(|i| json!({
            "name": i.name, "unit": i.unit, "areas_themselves": i.areas.map(short),
            "by_number_of_zones": i.spreads.iter().step_by(i.spreads.len().div_ceil(12))
                .map(|s| json!({ "zones": s.zones, "mean": s.mean.map(short), "least": s.least.map(short), "most": s.most.map(short) })).collect::<Vec<_>>(),
            "slope_against_log10_of_zones": i.trend.as_ref().map(|t| json!({ "slope": short(t.slope), "r_squared": short(t.r_squared), "from_zones": t.from })),
        })).collect();
    let mut answer = json!({ "comparison": id, "indicators": shown });
    if random {
        answer["zonings_at_each_number"] = a.zonings.unwrap_or(100).into();
        answer["every_zoning_equally_likely"] = found.fair.into();
    } else {
        answer["note"] = "These are all results of the runs, which were designed for a goal and are not typical zonings.".into();
    }
    Ok(answer)
}
