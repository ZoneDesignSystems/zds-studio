//! Designing zones, and looking at the results.

use crate::{Answer, Workshop, files::clip, input, migration::titles, panel::{alike, refine, settings}, plain_name, short};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use zds_core::{
    Aim, Content, ContiguitySpec, Control, Criterion, Error, Layer, Measure, Project, Question, Range, Rule, Spec, Variable, advise,
    flows::Kept, table::{Column, Value as Cell, column},
};

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum GoalKind {
    EqualTotals,
    SimilarValues,
    SimilarRates,
    KeepMovesInside,
}

/// One thing that the zones should achieve.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Goal {
    /// equal_totals: zones have about the same total of a field, such as population. similar_values: areas in a zone have similar values. similar_rates: the same for rates of a rare count, such as deaths, allowing for chance. keep_moves_inside: people who move stay in their zone; needs flows.
    kind: GoalKind,
    /// The field. For similar_rates the count of cases. For keep_moves_inside the name of the flows.
    field: String,
    /// Field to divide by: the population for similar_rates, the total for similar_values ("none" if no count).
    divide_by: Option<String>,
    /// How much this goal counts beside the others. 1 if left out.
    weight: Option<f64>,
    /// For similar_values with a few very large values: compare logarithms.
    logarithm: Option<bool>,
    /// Unusual. equal_totals: plain gaps, not squared. similar_rates: chi-square. keep_moves_inside: do not take off chance.
    other_measure: Option<bool>,
}

/// Areas with more people have more of nearly everything, so similar counts
/// only group areas of a similar size. Says so, with fields that can be the total.
fn count_alone(layer: &Layer, field: &str) -> Option<String> {
    let numbers = |c: &Column| c.values.iter().map(|v| if let Cell::Integer(n) = v { Some(*n) } else { None }).collect::<Option<Vec<i64>>>();
    let own = numbers(column(&layer.columns, field).ok()?)?;
    if own.iter().any(|n| *n < 0) {
        return None;
    }
    let mut totals: Vec<(i64, &str)> = layer.columns.iter().filter(|c| !c.name.eq_ignore_ascii_case(field))
        .filter_map(|c| Some((numbers(c)?, c.name.as_str()))).filter(|(n, _)| *n != own && n.iter().zip(&own).all(|(all, part)| all >= part)).map(|(n, name)| (n.iter().sum(), name)).collect();
    // The largest is most likely everyone.
    totals.sort_by_key(|t| -t.0);
    let shown: Vec<&str> = totals.iter().take(6).map(|t| t.1).collect();
    let there = if shown.is_empty() { "The project has no field that can be the total, so get it first".into() } else { format!("Fields that can be the total: {}", shown.join(", ")) };
    Some(format!("{field} looks like a count, and similar counts say little, because areas with more people have more. Give divide_by, the total that {field} is part of, to compare shares. {there}. If {field} is no count, such as an average, give divide_by \"none\""))
}

impl Goal {
    fn criterion(self) -> Result<Criterion, Error> {
        let Self { kind, field, divide_by, weight, logarithm, other_measure } = self;
        let other = other_measure.unwrap_or(false);
        let aim = match (kind, divide_by) {
            (GoalKind::EqualTotals, None) => Aim::EqualTotals { field, squared: !other },
            (GoalKind::SimilarValues, per) => Aim::SimilarValues { field, per, log: logarithm.unwrap_or(false) },
            (GoalKind::SimilarRates, Some(population)) => Aim::SimilarRates { cases: field, population, chi_square: other },
            (GoalKind::SimilarRates, None) => return input("similar_rates needs divide_by, the field with the population"),
            (GoalKind::KeepMovesInside, None) => Aim::MovesInside { flows: field, beyond_chance: !other },
            _ => return input("divide_by is only for similar_values and similar_rates"),
        };
        Ok(Criterion { aim, weight: weight.unwrap_or(1.0) })
    }
}

/// Settings that all kinds of search share.
#[derive(Deserialize, JsonSchema)]
struct Search {
    /// Name of the project.
    project: String,
    /// Name for this design, such as "12 equal regions". Using it again keeps earlier results.
    name: String,
    /// What the zones should achieve.
    #[schemars(required)]
    goals: Option<Vec<Goal>>,
    /// Fewest areas in a zone. 3 if left out; 1 sets no limit.
    fewest_areas: Option<usize>,
    /// How much compact shapes count: 0 (if left out) not at all, 1 as much as all goals together.
    compactness: Option<f64>,
    /// Random starts. More are slower but can be better. 50 if left out.
    starts: Option<usize>,
    /// Also count areas that touch at one point only as neighbours.
    corners_touch: Option<bool>,
    /// Link islands to the nearest area. Yes if left out.
    link_islands: Option<bool>,
}

impl Search {
    /// Keeps the settings in the project under their name.
    fn save(self, workshop: &Workshop, zones: Option<usize>) -> Result<(Project, String, Spec), Error> {
        let mut project = workshop.change(&self.project)?;
        // What is left out is as in the app's Design panel, if something is set there.
        let panel = workshop.panel(&project).map(|p| p.spec);
        let as_there = self.goals.is_none();
        let mut criteria: Vec<Criterion> = Vec::new();
        let layer = project.layer()?;
        for mut goal in self.goals.unwrap_or_default() {
            let decided = if matches!(goal.kind, GoalKind::SimilarValues) { goal.logarithm } else { goal.other_measure }.is_some();
            let own = goal.divide_by.is_none();
            if matches!(goal.kind, GoalKind::SimilarValues) && goal.divide_by.as_ref().is_some_and(|d| d.eq_ignore_ascii_case("none")) && column(&layer.columns, "none").is_err() {
                goal.divide_by = None;
            }
            let mut criterion = goal.criterion()?;
            // What the person set is their choice.
            let theirs = panel.as_ref().is_some_and(|p| p.criteria.iter().any(|c| alike(&c.aim, &criterion.aim)));
            if let (true, false, Aim::SimilarValues { field, per: None, .. }) = (own, theirs, &criterion.aim)
                && let Some(why) = count_alone(&layer, field)
            {
                return input(why);
            }
            if let Some(panel) = &panel {
                refine(&mut criterion.aim, panel, decided);
            }
            if criteria.iter().any(|c: &Criterion| alike(&c.aim, &criterion.aim)) {
                return input("two goals are the same; give each goal once");
            }
            criteria.push(criterion);
        }
        if let (true, Some(panel)) = (as_there, &panel) {
            criteria = panel.criteria.clone();
        }
        if criteria.is_empty() {
            return input("give at least one goal");
        }
        let Some(zones) = zones.or(panel.as_ref().map(|p| p.zones).filter(|z| *z > 0)) else { return input("give the number of zones") };
        if cfg!(target_family = "wasm") && zones > crate::WEB_MOST_ZONES {
            return input(format!("the web version makes up to {} zones; the desktop app can make more", crate::WEB_MOST_ZONES));
        }
        let spec = Spec {
            criteria,
            zones,
            compactness: self.compactness.or(panel.as_ref().map(|p| p.compactness)).unwrap_or(0.0),
            runs: self.starts.or(panel.as_ref().map(|p| p.runs)).unwrap_or(50).clamp(1, 1000),
            seed: panel.as_ref().map_or(1, |p| p.seed),
            max_sweeps: panel.as_ref().map_or(1000, |p| p.max_sweeps),
            contiguity: ContiguitySpec {
                rule: match self.corners_touch {
                    Some(true) => Rule::Queen,
                    Some(false) => Rule::Rook,
                    None => panel.as_ref().map_or(Rule::Rook, |p| p.contiguity.rule),
                },
                tolerance: panel.as_ref().and_then(|p| p.contiguity.tolerance),
                link_islands: self.link_islands.or(panel.as_ref().map(|p| p.contiguity.link_islands)).unwrap_or(true),
                edits: project.link_edits()?,
            },
            // The card can do only some goals, so it is taken over only with them.
            graphics_card: panel.as_ref().filter(|_| as_there).and_then(|p| p.graphics_card.clone()),
            annealing: panel.as_ref().is_none_or(|p| p.annealing),
            exact_groups: panel.as_ref().is_none_or(|p| p.exact_groups),
            fewest: self.fewest_areas.or(panel.as_ref().map(|p| p.fewest)).unwrap_or(3).max(1),
            balance: true,
        };
        // Wrong names of fields are told before anything is kept.
        let layer = project.layer_for(&spec)?;
        spec.objective(&layer)?;
        let name = self.name.trim().to_owned();
        project.save_scenario(&name, &spec)?;
        Ok((project, name, spec))
    }
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct DesignZones {
    /// Number of zones to make.
    #[schemars(required)]
    zones: Option<usize>,
    #[serde(flatten)]
    search: Search,
}

pub(crate) fn design_zones(workshop: &Workshop, a: DesignZones, control: &Control) -> Answer {
    let _turn = workshop.turn();
    let (mut project, name, _) = a.search.save(workshop, a.zones)?;
    let run = project.run_with(&name, control)?;
    describe(&project, run, 1)
}

/// What one result of a run achieved, in terms that people use.
fn describe(project: &Project, run: i64, rank: i64) -> Answer {
    let summary = find_run(project, run)?;
    let spec = &summary.spec;
    let zone_of: Vec<u32> = project.zoning(run, rank)?.into_iter().map(|(_, z)| z - 1).collect();
    let mut areas = vec![0usize; spec.zones];
    zone_of.iter().for_each(|&z| areas[z as usize] += 1);
    let totals = project.zone_totals(run, rank)?;
    let flows = project.flows_for(spec)?;
    let relative = project.relative_scores(run, rank)?;
    // Worked out here, because models make mistakes when they divide.
    let mut shares: Vec<(String, Vec<f64>)> = Vec::new();
    let goals: Vec<Value> = spec.criteria.iter().enumerate().map(|(i, c)| {
        let mut goal = json!({ "goal": c.aim.to_string() });
        if spec.criteria.len() > 1 {
            goal["weight"] = short(c.weight);
        }
        match &c.aim {
            Aim::EqualTotals { field, .. } => {
                if let Some((_, sums)) = totals.iter().find(|t| t.0.eq_ignore_ascii_case(field)) {
                    let (least, most) = sums.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
                    let mean = sums.iter().sum::<f64>() / sums.len() as f64;
                    goal["smallest_zone"] = short(least);
                    goal["mean_zone"] = short(mean);
                    goal["largest_zone"] = short(most);
                    goal["furthest_from_mean_percent"] = short(100.0 * (most - mean).max(mean - least) / mean);
                }
            }
            Aim::MovesInside { flows: name, .. } => {
                if let Some((_, moves)) = flows.iter().find(|f| f.0 == *name) {
                    let (inside, chance) = Kept::new(moves, &zone_of, spec.zones).shares();
                    goal["moves_inside_percent"] = short(100.0 * inside);
                    goal["expected_by_chance_percent"] = short(100.0 * chance);
                }
            }
            Aim::SimilarValues { field: part, per: Some(whole), .. } | Aim::SimilarRates { cases: part, population: whole, .. } => {
                let sums = |name: &String| totals.iter().find(|t| t.0.eq_ignore_ascii_case(name)).map(|t| &t.1);
                if let (Some(part_sums), Some(whole_sums)) = (sums(part), sums(whole)) {
                    let share: Vec<f64> = part_sums.iter().zip(whole_sums).map(|(p, w)| 100.0 * p / w).collect();
                    let known = share.iter().copied().filter(|s| s.is_finite());
                    let (least, most) = known.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
                    goal["lowest_zone_per_100"] = short(least);
                    goal["highest_zone_per_100"] = short(most);
                    let name = format!("{part} per 100 {whole}");
                    if !shares.iter().any(|s| s.0 == name) {
                        shares.push((name, share));
                    }
                }
            }
            _ => {}
        }
        // For moves and totals the score itself has no plain meaning beside random zones.
        if let (Some(share), false) = (relative.get(i), matches!(c.aim, Aim::MovesInside { .. } | Aim::EqualTotals { .. })) {
            // As the app says it: so much better than random.
            goal["areas_inside_a_zone_more_alike_than_in_random_zones_percent"] = short(100.0 * (1.0 - share));
        }
        goal
    }).collect();
    let mut found = json!({ "run": run, "result": rank, "name": summary.scenario, "zones": spec.zones, "goals": goals });
    if rank == 1 {
        found["results_kept"] = summary.solutions.into();
        if let Some(v) = summary.variety {
            found["agreement"] = match (summary.solutions, v.best) {
                (starts, 1) if starts > 1 => format!("the starts do not agree: {starts} starts ended in {} different zonings, and only one found this best one; more starts may find a better one", v.different),
                (starts, best) => format!("{best} of {starts} starts found this best zoning, and none a better one; there were {} different zonings", v.different),
            }.into();
        }
        if summary.unconverged > 0 {
            found["warning"] = format!("{} starts stopped before they settled", summary.unconverged).into();
        }
    }
    let advice = advise(&project.layer()?, &spec.criteria);
    if !advice.skewed.is_empty() {
        found["advice"] = "A field has a few very large values that rule the result; logarithm would help.".into();
    } else if !advice.overlaps.is_empty() {
        found["advice"] = "Two goals nearly repeat each other; one may be enough.".into();
    }
    const MOST: usize = 60;
    found["zone_list"] = (0..spec.zones.min(MOST)).map(|z| {
        let mut zone = json!({ "zone": z + 1, "areas": areas[z] });
        totals.iter().for_each(|(name, sums)| zone[format!("total {name}")] = short(sums[z]));
        shares.iter().for_each(|(name, share)| zone[name.as_str()] = short(share[z]));
        zone
    }).collect();
    if spec.zones > MOST {
        found["zone_list_note"] = format!("only the first {MOST} zones; export has all").into();
    }
    Ok(found)
}

fn find_run(project: &Project, run: i64) -> Result<zds_core::project::RunSummary, Error> {
    let runs = project.runs()?;
    let there: Vec<String> = runs.iter().map(|r| r.id.to_string()).collect();
    runs.into_iter().find(|r| r.id == run).ok_or_else(|| {
        Error::Input(if there.is_empty() { "this project has no runs yet; use design_zones".into() } else { format!("there is no run {run}; the runs are {}", there.join(", ")) })
    })
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct FindNumber {
    /// Fewest zones to try. 2 if left out.
    from: Option<usize>,
    /// Most zones to try. If left out, a quarter of the areas, up to 100 on most maps.
    to: Option<usize>,
    /// Judge by AIC, which allows more zones than the usual BIC.
    aic: Option<bool>,
    #[serde(flatten)]
    search: Search,
}

pub(crate) fn find_number_of_zones(workshop: &Workshop, a: FindNumber, control: &Control) -> Answer {
    let _turn = workshop.turn();
    let project = workshop.look(&a.search.project)?;
    let fewest = a.search.fewest_areas.or(workshop.panel(&project).map(|p| p.spec.fewest)).unwrap_or(3).max(1);
    let areas = project.layer()?.len();
    drop(project);
    let from = a.from.unwrap_or(2);
    let most = (areas / 4).clamp(2, (areas / 50).max(100)).min(areas / (2 * fewest)).max(from.max(2));
    let range = Range { lowest: from, highest: a.to.unwrap_or(most), measure: if a.aic == Some(true) { Measure::Aic } else { Measure::Bic }, shuffles: 19 };
    let (mut project, name, spec) = a.search.save(workshop, Some(from))?;
    let id = project.explore(&name, &range, control)?;
    let Some(found) = project.explorations()?.into_iter().find(|e| e.id == id) else { return input("the range was not stored") };
    let points = &found.curve.points;
    // Enough to see the shape of the curve.
    let every = points.len().div_ceil(40);
    let shown: Vec<Value> = points.iter().step_by(every).map(|p| {
        let mut point = json!({ "zones": p.zones });
        for (c, share) in spec.criteria.iter().zip(&p.relative) {
            point[c.aim.to_string()] = short(100.0 * share);
        }
        if let Some(e) = p.evidence {
            point[if a.aic == Some(true) { "aic" } else { "bic" }] = short(if a.aic == Some(true) { e.aic } else { e.bic });
        }
        point
    }).collect();
    let mut answer = json!({ "tried": [range.lowest, range.highest], "percent_of_random_zones_left_by_number": shown });
    match &found.suggested {
        Some(s) => {
            answer["suggested"] = json!({ "zones": s.zones, "about_as_good_from": s.from, "to": s.to, "because": "a smooth curve through the bic or aic values is lowest there; single values jump by luck" });
            if s.zones == 1 {
                answer["warning"] = "No zoning beats chance, so the values show no regional pattern.".into();
            } else if s.zones == range.lowest || s.zones == range.highest {
                answer["warning"] = "This is the end of the range, so the best number may lie beyond it.".into();
            }
        }
        None => answer["note"] = "These goals have no statistical best number. Choose where more zones bring little, or by what the zones are for, and tell the person that it is a choice.".into(),
    }
    if let Some(lucky) = found.curve.lucky {
        answer["shuffled_maps_as_patterned"] = format!("{lucky} of {}", range.shuffles).into();
    }
    Ok(answer)
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct StudyZonings {
    /// Number of zones.
    #[schemars(required)]
    zones: Option<usize>,
    /// Also study every number of zones up to this one, for the scale effect.
    up_to: Option<usize>,
    /// First variable of the statistics, such as a field with a rate.
    x: Option<String>,
    /// Field to divide the first variable by.
    x_divide_by: Option<String>,
    /// Second variable, compared with the first by correlation and regression.
    y: Option<String>,
    /// Field to divide the second variable by.
    y_divide_by: Option<String>,
    /// Field whose totals should vary little between zones, such as population. Zones also count by it in weighted statistics.
    size: Option<String>,
    #[serde(flatten)]
    search: Search,
}

pub(crate) fn study_zonings(workshop: &Workshop, a: StudyZonings, control: &Control) -> Answer {
    let _turn = workshop.turn();
    let variable = |field: Option<String>, per| field.map(|field| Variable { field, per });
    let question = Question { x: variable(a.x, a.x_divide_by), y: variable(a.y, a.y_divide_by), size: a.size };
    let (mut project, name, _) = a.search.save(workshop, a.zones)?;
    let ids = project.study_scales(&name, a.up_to, &question, control)?;
    let studies = project.studies()?;
    let mut found: Vec<Value> = ids.iter().filter_map(|id| studies.iter().find(|s| s.id == *id)).map(|study| {
        let f = &study.findings;
        json!({
            "study": study.id,
            "zones": study.spec.zones,
            "possible_zonings": f.count.as_deref().unwrap_or("too many to count on this map"),
            "studied": f.studied,
            "all_were_visited": f.complete,
            "best_is_proven": f.proven,
            "usual_search_is_worse_by_percent": short(100.0 * (f.search / f.best - 1.0).max(0.0)),
            "studied_better_than_usual_search": f.better_than_search,
            "best_zoning": study.best.iter().map(|(k, v)| (k.clone(), short(*v))).collect::<BTreeMap<_, _>>(),
            "spread_over_zonings": f.spreads.iter().map(|s| json!({
                "statistic": s.statistic, "least": short(s.least), "percentile_5": short(s.percentiles[0]), "median": short(s.percentiles[2]),
                "percentile_95": short(s.percentiles[4]), "most": short(s.most), "areas_themselves": s.areas.map(short),
            })).collect::<Vec<_>>(),
        })
    }).collect();
    match found.len() {
        0 => input("the study was not stored"),
        1 => Ok(found.remove(0)),
        _ => Ok(json!({ "studies_by_number_of_zones": found })),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckBorders {
    /// Name of the project.
    project: String,
    /// Number of the run.
    run: Option<i64>,
    /// Or number of a study that visited all zonings, for exact shares.
    study: Option<i64>,
    /// How many percent worse than the best still counts as good, 1 to 20. 5 if left out.
    percent: Option<usize>,
}

pub(crate) fn check_borders(workshop: &Workshop, a: CheckBorders, control: &Control) -> Answer {
    let _turn = workshop.turn();
    let mut project = workshop.look(&a.project)?;
    let percent = a.percent.unwrap_or(5);
    let (found, zone_of) = match (a.run, a.study) {
        (Some(run), None) => {
            find_run(&project, run)?;
            (project.run_borders(run, percent, 1, control)?, project.zoning(run, 1)?.into_iter().map(|(_, z)| z - 1).collect::<Vec<u32>>())
        }
        (None, Some(study)) => match project.study_borders(study, percent)? {
            Some(found) => (found, project.study_zoning(study, "best", 1)?),
            None => return input("this study did not visit all zonings, or is not there; use a run"),
        },
        _ => return input("give either run or study"),
    };
    let layer = project.layer()?;
    let titles = titles(&layer);
    let name = |u: u32| clip(titles.as_ref().map_or(&layer.ids[u as usize], |t| &t[u as usize]));
    // The borders of the best zoning, each with the share of good zonings that have it too.
    let mut own: Vec<_> = found.borders.iter().filter(|b| zone_of[b.areas.0 as usize] != zone_of[b.areas.1 as usize]).collect();
    own.sort_by(|a, b| a.share.total_cmp(&b.share));
    if own.is_empty() {
        return input("the best zoning has one zone only, so there are no borders");
    }
    let part = |from: f64, to: f64| short(100.0 * own.iter().filter(|b| b.share >= from && b.share < to).count() as f64 / own.len() as f64);
    let zones = zone_of.iter().max().map_or(0, |z| z + 1);
    let mut by_zone: Vec<(u32, f64)> = (0..zones).filter_map(|z| {
        let shares: Vec<f64> = own.iter().filter(|b| zone_of[b.areas.0 as usize] == z || zone_of[b.areas.1 as usize] == z).map(|b| b.share).collect();
        (!shares.is_empty()).then(|| (z + 1, shares.iter().sum::<f64>() / shares.len() as f64))
    }).collect();
    by_zone.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut answer = json!({
        "good_means": format!("at most {percent}% worse than the best"),
        "of_the_borders_of_the_best_zoning": { "certain_percent": part(0.9, f64::INFINITY), "likely_percent": part(0.5, 0.9), "doubtful_percent": part(0.0, 0.5) },
        "certain_means": "in at least 90% of good zonings; doubtful: in less than half",
        "average_certainty_of_the_borders_of_each_zone": by_zone.iter().take(30).map(|(z, share)| json!([format!("zone {z}"), format!("{:.0}%", 100.0 * share)])).collect::<Vec<_>>(),
        "most_doubtful_borders": own.iter().take(8).map(|b| json!([name(b.areas.0), name(b.areas.1), format!("{:.0}%", 100.0 * b.share)])).collect::<Vec<_>>(),
        "exact": found.zonings.is_some(),
        "on_the_map": "the person sees all with \"Show how certain borders are\" in the Runs panel",
    });
    match (found.zonings, found.doubt) {
        (Some(all), _) => answer["good_zonings"] = all.into(),
        (_, Some(doubt)) => answer["shares_may_be_off_by_points"] = short(100.0 * doubt),
        _ => {}
    }
    Ok(answer)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DescribeRun {
    /// Name of the project.
    project: String,
    /// Number of the run.
    run: i64,
    /// Which result of the run, 1 being the best. 1 if left out.
    result: Option<i64>,
}

pub(crate) fn describe_run(workshop: &Workshop, a: DescribeRun, _: &Control) -> Answer {
    let project = workshop.look(&a.project)?;
    let run = find_run(&project, a.run)?;
    let mut found = describe(&project, a.run, a.result.unwrap_or(1))?;
    found["settings"] = settings(&run.spec).into_iter().map(|(name, value)| (name.to_owned(), value.into())).collect::<serde_json::Map<_, _>>().into();
    Ok(found)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShowZones {
    /// Name of the project.
    project: String,
    /// Number of the run.
    run: i64,
    /// Which result of the run, 1 being the best. 1 if left out.
    result: Option<i64>,
    /// Only areas of this zone.
    zone: Option<u32>,
    /// Only areas whose code or name contains this text.
    find: Option<String>,
    /// Field with the names of the areas, to show beside their codes.
    name_field: Option<String>,
    /// Areas to pass over, to go on after an earlier answer.
    #[serde(default)]
    skip: usize,
}

pub(crate) fn show_zones(workshop: &Workshop, a: ShowZones, _: &Control) -> Answer {
    const MOST: usize = 150;
    let project = workshop.look(&a.project)?;
    find_run(&project, a.run)?;
    let zoning = project.zoning(a.run, a.result.unwrap_or(1))?;
    let layer = project.layer()?;
    let names = a.name_field.as_deref().map(|f| column(&layer.columns, f)).transpose()?;
    let find = a.find.map(|f| f.trim().to_lowercase());
    let areas: Vec<(String, Option<String>, u32)> = zoning.into_iter().enumerate()
        .map(|(i, (id, zone))| (id, names.and_then(|n| n.values[i].text()), zone))
        .filter(|(_, _, zone)| a.zone.is_none_or(|z| z == *zone))
        .filter(|(id, name, _)| find.as_ref().is_none_or(|f| id.to_lowercase().contains(f) || name.as_ref().is_some_and(|n| n.to_lowercase().contains(f))))
        .collect();
    let mut found = json!({ "count": areas.len(), "areas": areas.iter().skip(a.skip).take(MOST).map(|(id, name, zone)| match name {
        Some(name) => json!({ "area": clip(id), "name": clip(name), "zone": zone }),
        None => json!({ "area": clip(id), "zone": zone }),
    }).collect::<Vec<_>>() });
    if areas.len() > a.skip + MOST {
        found["next"] = format!("more follow; call again with skip {}", a.skip + MOST).into();
    }
    Ok(found)
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum What {
    AreasWithZones,
    MergedZones,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Format {
    Csv,
    Gpkg,
    Shp,
    Parquet,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Export {
    /// Name of the project.
    project: String,
    /// Number of the run.
    run: i64,
    /// Which result of the run, 1 being the best. 1 if left out.
    result: Option<i64>,
    /// areas_with_zones: every area with its zone number. merged_zones: one shape for each zone, with its totals.
    what: What,
    /// csv is a table without shapes, gpkg a GeoPackage, shp a shapefile, parquet a GeoParquet file.
    format: Format,
}

pub(crate) fn export(workshop: &Workshop, a: Export, _: &Control) -> Answer {
    let project = workshop.look(&a.project)?;
    find_run(&project, a.run)?;
    let (content, word) = match a.what {
        What::AreasWithZones => (Content::Areas, "areas"),
        What::MergedZones => (Content::Zones, "zones"),
    };
    let ending = match a.format {
        Format::Csv => "csv",
        Format::Gpkg => "gpkg",
        Format::Shp => "shp",
        Format::Parquet => "parquet",
    };
    let rank = a.result.unwrap_or(1);
    let stem = project.path().file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stem: String = stem.chars().take(50).collect();
    let name = format!("{} run {} result {rank} {word}", plain_name(&stem).unwrap_or("project"), a.run);
    if cfg!(target_family = "wasm") {
        // The page downloads whatever is written there.
        let file = format!("{name}.{ending}");
        project.export(a.run, rank, content, &std::path::Path::new("/out").join(&file))?;
        return Ok(json!({ "saved": file, "where": "in the downloads of the person's browser" }));
    }
    let path = workshop.new_file(&name, ending)?;
    project.export(a.run, rank, content, &path)?;
    Ok(json!({ "saved": path }))
}
