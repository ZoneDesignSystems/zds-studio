//! The skill: how to do each job, and every method, as pages that an agent
//! opens when it needs them. Other programs can read the same files.

use crate::{Answer, Workshop, input};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use zds_core::Control;

macro_rules! pages {
    ($folder:literal: $($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../skills/zds-studio/", $folder, "/", $name, ".md")))),+]
    };
}

/// Jobs that people have, by the names of their pages.
const JOBS: &[(&str, &str)] = pages!("jobs": "alike-areas", "equal-shares", "rare-cases", "regions-of-moves", "who-gains-and-loses", "do-zones-matter");

/// Methods, each explained once. Jobs share them.
const METHODS: &[(&str, &str)] = pages!("methods":
    "data", "neighbours", "equal-totals", "similar-values", "similar-rates", "moves-inside", "several-goals", "zone-settings", "number-of-zones",
    "how-good", "certain-borders", "every-zoning", "migration-indicators", "distance-model", "migration-scales", "save-and-report",
);

pub(crate) const ABOUT: &str = "Opens pages of the guide: how to do a job well, how to read its results, and what to avoid. Read the page of the job before you design or measure for the first time; it comes with the methods that the job always needs. Jobs: alike-areas (where something is common, zones that are alike), equal-shares (equal totals or workload), rare-cases (rates of few cases, luck), regions-of-moves, who-gains-and-loses (migration, distance), do-zones-matter (certainty of borders, chance, other zones, scale). Methods for special cases: several-goals, neighbours (bridges), how-good (is it the best), certain-borders, every-zoning, distance-model, migration-scales, number-of-zones, save-and-report (what to write in a paper).";

/// A job that a person can choose from a list.
#[derive(Clone, Debug, Serialize)]
pub struct Job {
    pub name: &'static str,
    pub title: &'static str,
    pub about: &'static str,
}

pub fn jobs() -> Vec<Job> {
    JOBS.iter().map(|(name, text)| {
        let mut lines = text.lines().filter(|l| !l.is_empty());
        Job { name, title: lines.next().unwrap_or_default().trim_start_matches("# "), about: lines.next().unwrap_or_default() }
    }).collect()
}

/// Long pages make models write long answers.
#[cfg(feature = "chat")]
const SHORT: &str = "\n(End of the guide. It is for your work, not for your answer: that stays at most three short sentences, with only the one or two numbers that matter most. Only what the person will write in a paper may be a list, and complete. Settings that the person made come before the guide.)";

/// The page of a job, with the methods that it always needs.
#[cfg(feature = "chat")]
pub(crate) fn job(name: &str) -> Option<String> {
    JOBS.iter().find(|j| j.0 == name).map(|j| pages(&[j.0]).0 + SHORT)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadGuide {
    /// Names of one job, and of methods if needed.
    pages: Vec<String>,
}

/// The methods named in the line of a job that begins with this word.
fn named(job: &str, line: &str) -> Vec<&'static str> {
    let line = job.lines().find(|l| l.starts_with(line)).unwrap_or_default();
    line.split('`').skip(1).step_by(2).filter_map(|name| METHODS.iter().find(|m| m.0 == name)).map(|m| m.0).collect()
}

pub(crate) fn read_guide(#[cfg_attr(not(feature = "chat"), expect(unused_variables))] workshop: &Workshop, a: ReadGuide, _: &Control) -> Answer {
    let (mut text, unknown) = pages(&a.pages);
    if !unknown.is_empty() {
        let all: Vec<&str> = JOBS.iter().chain(METHODS).map(|p| p.0).collect();
        let missing = format!("there is no page {}; the pages are {}", unknown.join(", "), all.join(", "));
        if text.is_empty() {
            return input(missing);
        }
        text = format!("({missing}. Open the right one if you need it.)\n\n{text}");
    }
    #[cfg(feature = "chat")]
    if workshop.desk.is_some() {
        text += SHORT;
    }
    Ok(text.into())
}

/// Pages one after the other, and the names that are not there.
fn pages(wanted: &[impl AsRef<str>]) -> (String, Vec<String>) {
    let mut names: Vec<&str> = Vec::new();
    let mut unknown = Vec::new();
    for page in wanted {
        // As in the list of the skill, or with other spelling.
        let page = page.as_ref().trim().trim_end_matches(".md").rsplit('/').next().unwrap_or_default().to_lowercase().replace([' ', '_'], "-");
        if let Some(job) = JOBS.iter().find(|j| j.0 == page) {
            names.push(job.0);
            names.extend(named(job.1, "Always:"));
        } else if let Some(method) = METHODS.iter().find(|m| m.0 == page) {
            names.push(method.0);
        } else {
            unknown.push(page);
        }
    }
    let mut text: Vec<&str> = Vec::new();
    for page in names.iter().filter_map(|n| JOBS.iter().chain(METHODS).find(|p| p.0 == *n)) {
        if !text.contains(&page.1) {
            text.push(page.1);
        }
    }
    (text.join("\n"), unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, fs, path::Path};

    fn folder() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/zds-studio")
    }

    #[test]
    fn every_page_is_given_and_listed() {
        let list = fs::read_to_string(folder().join("SKILL.md")).unwrap();
        for (kind, pages) in [("jobs", JOBS), ("methods", METHODS)] {
            let mut files: Vec<String> = fs::read_dir(folder().join(kind)).unwrap().map(|f| f.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned()).collect();
            let mut names: Vec<&str> = pages.iter().map(|p| p.0).collect();
            files.sort();
            names.sort();
            assert_eq!(files, names);
            names.iter().for_each(|n| assert!(list.contains(&format!("`{kind}/{n}.md`")), "SKILL.md does not list {n}"));
        }
        assert!(jobs().iter().all(|j| !j.title.is_empty() && j.about.ends_with('.')));
        JOBS.iter().for_each(|j| assert!(ABOUT.contains(j.0), "the tool does not name {}", j.0));
    }

    /// Whatever the app can do is explained, and used by some job.
    #[test]
    fn nothing_is_left_out() {
        let mut used = HashSet::new();
        for (name, text) in JOBS {
            let (always, sometimes) = (named(text, "Always:"), named(text, "If needed:"));
            assert!(!always.is_empty() && always.iter().all(|m| !sometimes.contains(m)), "{name}");
            used.extend(always);
            used.extend(sometimes);
        }
        METHODS.iter().for_each(|m| assert!(used.contains(m.0), "no job uses {}", m.0));

        let all: String = METHODS.iter().map(|m| m.1).collect();
        let missing = std::cell::RefCell::new(Vec::new());
        let word = |w: &str| if !all.contains(w) { missing.borrow_mut().push(w.to_owned()) };
        for tool in crate::tools().iter().filter(|t| !["check_job", "read_guide", "show_zones"].contains(&t.name)) {
            word(tool.name);
        }
        #[cfg(feature = "chat")]
        crate::data::tools().iter().for_each(|t| word(t.name));
        // The settings of the tools that hold methods. Names of files and fields need no explanation.
        let plain = ["project", "name", "goals", "zones", "run", "result", "from", "to", "step", "zonings", "flows", "population", "x", "y", "size"];
        for tool in crate::tools().iter().filter(|t| ["design_zones", "find_number_of_zones", "study_zonings", "check_borders", "measure_migration", "compare_scales"].contains(&t.name)) {
            tool.schema["properties"].as_object().unwrap().keys().filter(|k| !plain.contains(&k.as_str())).for_each(|k| word(k));
        }
        let design = crate::tools().into_iter().find(|t| t.name == "design_zones").unwrap();
        let goal = &design.schema["properties"]["goals"]["items"]["properties"];
        goal.as_object().unwrap().keys().filter(|k| k.as_str() != "kind").for_each(|k| word(k));
        goal["kind"]["enum"].as_array().unwrap().iter().for_each(|k| word(k.as_str().unwrap()));
        assert!(missing.borrow().is_empty(), "no method explains {:?}", missing.borrow());
    }

    #[test]
    fn a_job_comes_with_its_methods_and_nothing_twice() {
        let workshop = Workshop::new(tempfile::tempdir().unwrap().path().into()).unwrap();
        let read = |pages: &[&str]| read_guide(&workshop, ReadGuide { pages: pages.iter().map(|p| p.to_string()).collect() }, &Control::default());
        let text = read(&["Rare cases", "methods/data.md"]).unwrap();
        let text = text.as_str().unwrap();
        assert!(text.starts_with("# Rates of rare cases") && text.contains("# Goal: similar rates"));
        assert_eq!(text.matches("# Data: counts").count(), 1);
        let text = read(&["similar-areas", "how-good"]).unwrap();
        assert!(text.as_str().unwrap().starts_with("(there is no page similar-areas; the pages are alike-areas"));
        assert!(read(&["weather"]).unwrap_err().to_string().contains("the pages are alike-areas"));
    }
}
