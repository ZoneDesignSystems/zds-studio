//! The settings that a person has in the app's Design panel. An agent is told
//! of them, and what it leaves out of a design is taken from them.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use zds_core::{Aim, Rule, Spec, migration::Places};

#[derive(Clone, Debug, Deserialize)]
pub struct Panel {
    pub name: String,
    /// Goals that are not complete are left out, and 0 zones means none given.
    pub spec: Spec,
    /// The person wants the number of zones to be found between these.
    pub find_between: Option<(usize, usize)>,
}

/// What the Migration panel is set to.
#[derive(Clone, Debug, Deserialize)]
pub struct MovesPanel {
    pub flows: String,
    /// Fewest movers that connect two places.
    pub least: f64,
}

/// Migration that an agent worked out, for the window to show.
#[derive(Clone, Debug, Serialize)]
pub struct Sight {
    pub project: PathBuf,
    pub flows: String,
    pub places: Places,
    /// Key of the indicator to colour the map by.
    pub indicator: Option<String>,
}

/// Settings by the names that the tools use, as text.
pub(crate) fn settings(spec: &Spec) -> Vec<(&'static str, String)> {
    let all: f64 = spec.criteria.iter().map(|c| c.weight).sum();
    let goals: Vec<String> = spec.criteria.iter().map(|c| {
        let goal = match &c.aim {
            Aim::EqualTotals { field, squared } => format!("equal_totals of {field}{}", if *squared { "" } else { ", gaps not squared" }),
            Aim::SimilarValues { field, per, log } => {
                format!("similar_values of {field}{}{}", per.as_ref().map_or(String::new(), |p| format!(" divide_by {p}")), if *log { ", logarithm" } else { "" })
            }
            Aim::SimilarRates { cases, population, chi_square } => format!("similar_rates of {cases} divide_by {population}{}", if *chi_square { ", chi-square" } else { "" }),
            Aim::MovesInside { flows, beyond_chance } => format!("keep_moves_inside of {flows}{}", if *beyond_chance { "" } else { ", not only beyond chance" }),
        };
        if spec.criteria.len() > 1 { format!("{goal} (weight {:.0}%)", 100.0 * c.weight / all) } else { goal }
    }).collect();
    let yes = |b: bool| if b { "yes" } else { "no" }.to_owned();
    let links = spec.contiguity.edits.linked.len() + spec.contiguity.edits.unlinked.len();
    vec![
        ("goals", if goals.is_empty() { "none yet".into() } else { goals.join(" + ") }),
        ("zones", if spec.zones == 0 { "not given".into() } else { spec.zones.to_string() }),
        ("fewest_areas", spec.fewest.to_string()),
        ("compactness", spec.compactness.to_string()),
        ("starts", spec.runs.to_string()),
        ("corners_touch", yes(spec.contiguity.rule == Rule::Queen)),
        ("link_islands", yes(spec.contiguity.link_islands)),
        ("links changed by hand", links.to_string()),
        ("tolerance of borders", spec.contiguity.tolerance.map_or("usual".into(), |t| t.to_string())),
        ("seed", spec.seed.to_string()),
        ("improve the best starts", yes(spec.annealing)),
        ("solve small groups exactly", yes(spec.exact_groups)),
        ("graphics card", yes(spec.graphics_card.is_some())),
    ]
}

/// What an agent is told, with the differences from the design that is shown,
/// such as "run 3".
pub fn describe(panel: Option<&Panel>, shown: Option<(&str, &Spec)>) -> String {
    let Some(panel) = panel else { return "The person has set nothing in the Design panel yet.".into() };
    let now = settings(&panel.spec);
    // The first five matter most; the others only when they differ.
    let main: Vec<String> = now.iter().take(5).map(|(name, value)| format!("{name}: {value}")).collect();
    let mut text = format!("The Design panel holds \"{}\", with {}.", panel.name, main.join("; "));
    if let Some((from, to)) = panel.find_between {
        text += &format!(" There the number of zones is to be found, trying {from} to {to}.");
    }
    if let Some((name, spec)) = shown {
        let other: Vec<String> = now.iter().zip(settings(spec)).filter(|(a, b)| a.1 != b.1).map(|(a, b)| format!("{} (panel {}, {name} {})", a.0, a.1, b.1)).collect();
        text += &if other.is_empty() { format!(" These are the settings of {name}.") } else { format!(" Changed since {name} and not designed yet: {}.", other.join("; ")) };
    }
    text
}

/// Whether two goals are about the same thing.
pub(crate) fn alike(a: &Aim, b: &Aim) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b) && a.fields() == b.fields() && a.flows() == b.flows()
}

/// Takes over the finer choices of a goal, unless the agent decided about them.
pub(crate) fn refine(aim: &mut Aim, panel: &Spec, decided: bool) {
    if decided {
        return;
    }
    let Some(same) = panel.criteria.iter().find(|c| alike(&c.aim, aim)) else { return };
    *aim = same.aim.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(zones: usize, weights: [f64; 2]) -> Spec {
        serde_json::from_value(json!({
            "criteria": [
                { "aim": "equal-totals", "field": "POP", "squared": true, "weight": weights[0] },
                { "aim": "similar-rates", "cases": "ILL", "population": "POP", "chi_square": true, "weight": weights[1] },
            ],
            "zones": zones, "compactness": 0.1, "runs": 20, "seed": 1, "max_sweeps": 1000, "fewest": 3,
            "contiguity": { "rule": "rook", "tolerance": null, "link_islands": false },
        })).unwrap()
    }

    #[test]
    fn changes_are_told_and_weights_compared_by_their_shares() {
        let panel = |spec| Panel { name: "Mine".into(), spec, find_between: None };
        assert!(describe(None, None).contains("nothing"));
        let same = describe(Some(&panel(spec(10, [50.0, 50.0]))), Some(("run 2", &spec(10, [1.0, 1.0]))));
        assert!(same.contains("equal_totals of POP (weight 50%) + similar_rates of ILL divide_by POP, chi-square (weight 50%)") && same.ends_with("These are the settings of run 2."), "{same}");
        let other = describe(Some(&panel(spec(12, [50.0, 50.0]))), Some(("run 2", &spec(10, [1.0, 1.0]))));
        assert!(other.ends_with("Changed since run 2 and not designed yet: zones (panel 12, run 2 10)."), "{other}");
    }

    #[test]
    fn a_goal_keeps_its_finer_choices() {
        let mut aim = Aim::SimilarRates { cases: "ILL".into(), population: "POP".into(), chi_square: false };
        refine(&mut aim, &spec(1, [1.0, 1.0]), false);
        assert!(matches!(aim, Aim::SimilarRates { chi_square: true, .. }));
        let mut own = Aim::SimilarRates { cases: "ILL".into(), population: "POP".into(), chi_square: false };
        refine(&mut own, &spec(1, [1.0, 1.0]), true);
        assert!(matches!(own, Aim::SimilarRates { chi_square: false, .. }));
        let mut other = Aim::SimilarRates { cases: "OLD".into(), population: "POP".into(), chi_square: false };
        refine(&mut other, &spec(1, [1.0, 1.0]), false);
        assert!(matches!(other, Aim::SimilarRates { chi_square: false, .. }));
    }
}
