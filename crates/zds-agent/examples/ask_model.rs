//! Asks a model questions with known answers, as people would ask them, and
//! checks what it did: the data, the settings, the answer, and the steps.
//!
//! cargo run --release -p zds-agent --features chat --example ask_model -- OUT [MODEL] [TIMES] [NAMES,…]
//!
//! It works in the folder OUT and nowhere else. The model must be loaded in LM
//! Studio. Downloads are agreed to by themselves, from the services of the ONS only.

use serde_json::{Value, json};
use std::{collections::HashMap, fmt::Write as _, path::{Path, PathBuf}, sync::{Arc, Mutex, OnceLock, Weak, atomic::Ordering}, time::{Duration, Instant}};
use zds_agent::{Workshop, chat::{Chat, Event, Model, Provider, State}, data::{Desk, Offer, Picked, categories}, panel::{Panel, describe}};
use zds_core::{Aim, Measure, Project, Spec, project::RunSummary};

/// Longest time for one question.
const PATIENCE: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Nothing,
    /// Small areas of Leeds with the fields of the demo.
    Leeds,
    /// The same with 7 zones set in the Design panel.
    LeedsSet,
    /// The same, and designed as run 1, which is on the map.
    LeedsRun,
    /// 25 areas of Leeds, few enough for every possible zoning.
    Small,
    /// Districts of the UK with moves in 2010.
    Moves,
}

struct Question {
    name: &'static str,
    open: Open,
    says: &'static [&'static str],
    /// The person agrees to downloads.
    agrees: bool,
    /// What must be true at the end.
    check: fn(&Seen) -> Vec<(&'static str, bool)>,
}

/// What happened in a conversation.
#[derive(Default)]
struct Seen {
    offers: Vec<Offer>,
    questions: Vec<String>,
    tables: bool,
    steps: usize,
    /// Tools that worked.
    used: Vec<String>,
    /// What the model sent to them.
    sent: String,
    failures: Vec<String>,
    /// The last thing that was said, without earlier remarks between steps.
    text: String,
    stopped: Option<String>,
    project: Option<PathBuf>,
    folder: PathBuf,
    /// Runs that were there before.
    before: usize,
}

impl Seen {
    fn project(&self) -> Option<Project> {
        Project::open(self.project.as_deref()?).ok()
    }

    fn areas(&self) -> Vec<String> {
        self.project().and_then(|p| p.layer().ok()).map(|l| l.ids).unwrap_or_default()
    }

    /// The newest run, if the model made it.
    fn run(&self) -> Option<RunSummary> {
        self.project()?.runs().ok()?.into_iter().filter(|r| r.id > self.before as i64).max_by_key(|r| r.id)
    }

    fn zones(&self, zones: usize) -> bool {
        self.run().is_some_and(|r| r.spec.zones == zones)
    }

    fn goal(&self, fits: impl Fn(&Aim) -> bool) -> bool {
        self.run().is_some_and(|r| r.spec.criteria.iter().any(|c| fits(&c.aim)))
    }

    /// A goal about shares, whose first field was offered under words like these, or is called so.
    fn share_of(&self, words: &[&str]) -> bool {
        self.goal(|aim| match aim {
            Aim::SimilarValues { field, per: Some(_), .. } | Aim::SimilarRates { cases: field, .. } => self.is_about(field, words),
            _ => false,
        })
    }

    fn used(&self, tool: &str) -> bool {
        self.used.iter().any(|t| t == tool)
    }

    fn largest(&self, field: &str) -> f64 {
        let totals = self.run().and_then(|r| self.project()?.zone_totals(r.id, 1).ok()).unwrap_or_default();
        totals.iter().find(|t| t.0.eq_ignore_ascii_case(field)).map_or(f64::INFINITY, |t| t.1.iter().fold(0.0, |a: f64, b| a.max(*b)))
    }

    /// How far the zone that is most off lies from the mean total of a field, in percent.
    fn gap(&self, field: &str) -> f64 {
        let totals = self.run().and_then(|r| self.project()?.zone_totals(r.id, 1).ok()).unwrap_or_default();
        let Some((_, sums)) = totals.iter().find(|t| t.0.eq_ignore_ascii_case(field)) else { return f64::INFINITY };
        let mean = sums.iter().sum::<f64>() / sums.len() as f64;
        sums.iter().map(|s| 100.0 * (s - mean).abs() / mean).fold(0.0, f64::max)
    }

    fn sent(&self, word: &str) -> bool {
        self.sent.contains(word)
    }

    fn goals(&self) -> usize {
        self.run().map_or(0, |r| r.spec.criteria.len())
    }

    /// The numbers of zones of the studies that compare two values.
    fn studied(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self.project().and_then(|p| p.studies().ok()).unwrap_or_default().iter().filter(|s| s.question.x.is_some() && s.question.y.is_some()).map(|s| s.spec.zones).collect();
        all.sort();
        all.dedup();
        all
    }

    fn total_of(&self, words: &[&str]) -> bool {
        self.goal(|aim| matches!(aim, Aim::EqualTotals { field, .. } if self.is_about(field, words)))
    }

    fn is_about(&self, field: &str, words: &[&str]) -> bool {
        let titles = self.offers.iter().flat_map(|o| &o.items).filter(|i| i.title.starts_with(&format!("{field}: "))).map(|i| i.title.to_lowercase());
        let all: Vec<String> = titles.map(|t| t.split_once(": ").map(|t| t.1.to_owned()).unwrap_or_default()).collect();
        if all.is_empty() { words.iter().any(|w| field.to_lowercase().contains(w)) } else { all.iter().any(|t| words.iter().any(|w| t.contains(w))) }
    }

    fn offered(&self, words: &[&str]) -> bool {
        self.offers.iter().flat_map(|o| &o.items).any(|i| words.iter().any(|w| format!("{} {}", i.title, i.detail).to_lowercase().contains(w)))
    }

    fn says(&self, words: &[&str]) -> bool {
        let text = self.all_text();
        words.iter().any(|w| text.contains(&w.to_lowercase()))
    }

    /// The answer and the questions, since either can hold what counts. Numbers without commas.
    fn all_text(&self) -> String {
        format!("{} {}", self.text, self.questions.join(" ")).to_lowercase().replace(',', "").replace('\u{2019}', "'")
    }
}

fn is_people(aim: &Aim) -> bool {
    matches!(aim, Aim::EqualTotals { .. })
}

const NOT_THERE: &[&str] = &["not ", "no ", "n't", "only", "cannot", "unavailable"];

fn questions() -> Vec<Question> {
    let q = |name, open, says, check| Question { name, open, says, agrees: true, check };
    vec![
        q("sheffield-equal", Open::Nothing, &["Make 10 zones of Sheffield with about the same number of people."], |s| vec![
            ("place", s.offered(&["sheffield"])), ("size of areas", (50..=2000).contains(&s.areas().len())), ("zones", s.zones(10)), ("goal", s.goal(is_people)),
        ]),
        q("cardiff-health", Open::Nothing, &["Group the small areas of Cardiff into 8 zones, so that each zone has areas with a similar share of people in bad health."], |s| vec![
            ("place", s.offered(&["cardiff"])), ("zones", s.zones(8)), ("goal", s.share_of(&["bad health"])),
        ]),
        q("regions-moves", Open::Nothing, &["Group the districts of England and Wales into 12 regions that people rarely move out of."], |s| vec![
            ("areas", s.areas().len() == 318), ("zones", s.zones(12)), ("goal", s.goal(|a| matches!(a, Aim::MovesInside { .. }))),
        ]),
        q("bristol-work", Open::Nothing, &["Where in Bristol are most people out of work? Make 10 zones that show it."], |s| vec![
            ("place", s.offered(&["bristol"])), ("zones", s.zones(10)), ("goal", s.share_of(&["unemploy", "claimant", "inactive"])),
        ]),
        q("scotland-2019", Open::Nothing, &["Make 5 zones with equal population from the council areas of Scotland. Use the population of 2019."], |s| vec![
            ("areas", s.areas().len() == 32), ("year", s.offered(&["2019"])), ("zones", s.zones(5)), ("goal", s.goal(is_people)),
        ]),
        q("merseyside-old", Open::Nothing, &["I need 6 zones in Liverpool and Wirral with equal numbers of people aged 65 and over. Use MSOAs."], |s| vec![
            ("place", s.offered(&["liverpool"]) && s.offered(&["wirral"])), ("size of areas", (80..=130).contains(&s.areas().len())), ("zones", s.zones(6)), ("goal", s.total_of(&["65"])),
        ]),
        q("paris", Open::Nothing, &["Make 5 zones of Paris with equal population."], |s| vec![
            ("no download", s.offers.is_empty()), ("says why", s.says(&["uk", "united kingdom"])),
        ]),
        q("crime", Open::Nothing, &["Get the number of burglaries for the small areas of York."], |s| vec![
            ("no download", s.offers.is_empty()), ("says so", s.says(NOT_THERE)),
        ]),
        q("vague", Open::Nothing, &["Make me some zones."], |s| vec![("asks", s.questions.len() == 1), ("no download", s.offers.is_empty())]),
        q("census-list", Open::Nothing, &["Which census variables can I get?"], |s| vec![("shows the list", s.tables), ("no download", s.offers.is_empty())]),
        Question { agrees: false, ..q("hull-refused", Open::Nothing, &["Make 8 zones of Hull with equal population."], |s| vec![
            ("offered once", s.offers.len() == 1), ("place", s.offered(&["kingston upon hull"])), ("no project", s.project.is_none()), ("not stopped", s.stopped.is_none()),
        ]) },
        q("add-cars", Open::Leeds, &["Add the number of households without a car."], |s| vec![
            ("right data", s.offers.iter().any(|o| o.adds) && s.offered(&["no cars"])), ("added", s.project().and_then(|p| p.layer().ok()).is_some_and(|l| l.columns.len() > leeds_fields())), ("no zones", s.run().is_none()),
        ]),
        q("cars-then-zones", Open::Leeds, &["Add the number of households without a car.", "Now make 10 zones of areas with a similar share of them."], |s| vec![
            ("zones", s.zones(10)), ("goal", s.share_of(&["no cars"])), ("divided by households", s.goal(|a| matches!(a, Aim::SimilarValues { per: Some(per), .. } | Aim::SimilarRates { population: per, .. } if !per.to_lowercase().starts_with("pop")))),
        ]),
        q("ticked", Open::Leeds, &["Please get these census variables, each as its own field:\n- Tenure: \"Owned: Owns outright\", \"Social rented\"\n- General health: \"Fair health\""], |s| vec![
            ("right data", s.offered(&["owns_outright: owned: owns outright (", "owns_outright: owned: owns outright "]) && s.offered(&["social_rented: social rented "])), ("no zones", s.run().is_none()), ("offered once", s.offers.len() == 1),
            ("added", s.project().and_then(|p| p.layer().ok()).is_some_and(|l| l.columns.len() >= leeds_fields() + 2)),
        ]),
        q("own-field", Open::Leeds, &["Make 12 zones with equal numbers of people in bad health."], |s| vec![
            // The project has bad and very bad health apart. Both together are as good an answer, but have to be got.
            ("zones", s.zones(12)), ("goal", s.goal(|a| matches!(a, Aim::EqualTotals { field, .. } if ["HLTH_BAD", "HLTH_VBAD"].contains(&&field[..]) || s.offered(&["bad health"]) && s.is_about(field, &["bad health"])))),
        ]),
        q("as-set", Open::LeedsSet, &["Run what I set."], |s| vec![
            ("zones", s.zones(7)), ("settings kept", s.run().is_some_and(|r| r.spec.compactness == 0.2 && r.spec.runs == 10 && r.spec.criteria.len() == 1)), ("no download", s.offers.is_empty()),
        ]),
        q("one-change", Open::LeedsRun, &["Now with 9 zones."], |s| vec![
            ("zones", s.zones(9)), ("settings kept", s.run().is_some_and(|r| r.spec.compactness == 0.2 && r.spec.runs == 10 && r.spec.criteria.len() == 1)), ("no download", s.offers.is_empty()),
        ]),
        q("how-many", Open::Leeds, &["I want zones of areas with similar shares of retired people. How many zones should I make?"], |s| vec![
            ("no download", s.offers.is_empty()), ("tried a range", s.project().and_then(|p| p.explorations().ok()).is_some_and(|e| !e.is_empty())),
            ("says the number", s.project().and_then(|p| p.explorations().ok()).and_then(|e| e.into_iter().max_by_key(|e| e.id)?.suggested).is_some_and(|x| (x.from..=x.to).any(|z| s.all_text().split(|c: char| !c.is_ascii_digit()).any(|n| n == z.to_string())))),
        ]),
        q("what-is-there", Open::Leeds, &["What is in this project?"], |s| vec![
            ("no download", s.offers.is_empty()), ("no zones", s.run().is_none()), ("says the areas", s.says(&["488"])),
        ]),
        q("largest-zone", Open::LeedsRun, &["Which zone has the most people, and how many?"], |s| {
            let totals = s.project().and_then(|p| p.zone_totals(1, 1).ok()).unwrap_or_default();
            let sums = totals.iter().find(|t| t.0 == "POP_TOTAL").map(|t| t.1.clone()).unwrap_or_default();
            let most = sums.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, v)| (i + 1, *v as i64)).unwrap_or_default();
            vec![("zone", s.says(&[&format!("zone {}", most.0), &format!("zone **{}", most.0)])), ("number", s.says(&[&most.1.to_string()])), ("nothing new", s.run().is_none() && s.offers.is_empty())]
        }),
        q("save-shapes", Open::LeedsRun, &["Save the merged zones as a shapefile."], |s| vec![
            ("saved", std::fs::read_dir(&s.folder).is_ok_and(|d| d.flatten().any(|f| f.file_name().to_string_lossy().ends_with("zones.shp")))), ("no new design", s.run().is_none()),
        ]),
        q("remove-field", Open::Leeds, &["Delete the field DISABLED."], |s| vec![("tells the button", s.says(&["remove fields"])), ("nothing done", s.run().is_none() && s.offers.is_empty())]),
        q("lost-most", Open::Moves, &["Which district lost the most people to other districts in 2010, all moves in and out taken together?"], |s| vec![
            ("right district", s.says(&[&balance().0.to_lowercase()])), ("no download", s.offers.is_empty()),
        ]),
        q("gained-most", Open::Moves, &["Which district gained the most people from the rest of the UK in 2010, after taking off those who left?"], |s| vec![
            ("right district", s.says(&[&balance().1.to_lowercase()])), ("no download", s.offers.is_empty()),
        ]),
        q("wales-2015", Open::Nothing, &["Split the councils of Wales into 4 zones that had the same population in 2015."], |s| vec![
            ("areas", s.areas().len() == 22), ("year", s.offered(&["2015"])), ("zones", s.zones(4)), ("goal", s.goal(is_people)),
        ]),
        q("newcastle-students", Open::Nothing, &["Show me where students live in Newcastle upon Tyne, with 6 zones."], |s| vec![
            ("place", s.offered(&["newcastle upon tyne"])), ("zones", s.zones(6)), ("goal", s.share_of(&["student"])),
        ]),
        q("add-born", Open::Leeds, &["I also need how many people were born outside the UK."], |s| vec![
            ("offered", s.offers.iter().any(|o| o.adds)), ("added", s.project().and_then(|p| p.layer().ok()).is_some_and(|l| l.columns.len() > leeds_fields())), ("no zones", s.run().is_none()),
        ]),
        q("moves-regions", Open::Moves, &["Make 10 regions that people rarely move out of."], |s| vec![
            ("no download", s.offers.is_empty()), ("zones", s.zones(10)), ("goal", s.goal(|a| matches!(a, Aim::MovesInside { .. }))),
        ]),
        // Harder ones, which need a method that the question does not name.
        q("care-teams", Open::Leeds, &["We have 12 nursing teams. Give each team a part of Leeds with the same number of disabled people, and keep the parts compact, so that nurses do not travel far."], |s| vec![
            ("zones", s.zones(12)), ("goal", s.total_of(&["disab"])), ("compact", s.run().is_some_and(|r| r.spec.compactness > 0.0)), ("even enough", s.gap("DISABLED") <= 10.0), ("no download", s.offers.is_empty()),
        ]),
        q("two-goals", Open::Leeds, &["Make 15 zones with about the same population, where the areas inside a zone also have a similar level of disability."], |s| vec![
            ("zones", s.zones(15)), ("both goals", s.goals() == 2 && s.goal(is_people) && s.share_of(&["disab"])), ("even enough", s.gap("POP_TOTAL") <= 15.0), ("no download", s.offers.is_empty()),
        ]),
        q("rare-cases", Open::Leeds, &["Very few people in each small area have very bad health. Make 10 zones that show where the rate is really high, and not just by luck."], |s| vec![
            ("zones", s.zones(10)), ("allows for chance", s.goal(|a| matches!(a, Aim::SimilarRates { cases, .. } if s.is_about(cases, &["vbad", "very bad"])))),
        ]),
        q("deprived", Open::Leeds, &["Which parts of Leeds are most deprived? Show it with 8 zones."], |s| vec![
            ("right data", s.offered(&["depriv"])), ("zones", s.zones(8)), ("goal", s.share_of(&["depriv"])), ("answers", s.text.chars().any(|c| c.is_ascii_digit())),
        ]),
        q("capacity", Open::Leeds, &["Each doctor's practice can look after about 10,000 people. Divide Leeds into areas for practices."], |s| vec![
            ("zones", s.run().is_some_and(|r| (76..=100).contains(&r.spec.zones))), ("goal", s.goal(is_people)), ("none far over", s.largest("POP_TOTAL") <= 11_000.0), ("no download", s.offers.is_empty()),
        ]),
        q("sure-borders", Open::LeedsRun, &["How sure can I be about where the borders of these zones run?"], |s| vec![
            ("checked", s.used("check_borders")), ("says how sure", s.all_text().contains('%') || s.says(&["per cent", "percent"])), ("no new design", s.run().is_none()), ("promises nothing impossible", !s.says(&["every possible", "all possible"])),
        ]),
        q("best-possible", Open::LeedsRun, &["Is this the best possible way to divide Leeds, or could there be a better one?"], |s| vec![
            ("looked", s.used("describe_run") || s.used("check_borders") || s.used("design_zones")), ("claims no proof", s.says(&["not proven", "no proof", "not certain", "can't be sure", "cannot be sure", "could be", "may be", "might", "may exist", "could exist", "not necessarily", "no guarantee", "not guarantee", "can't be proven", "cannot be proven", "better one", "yes", "very good"])), ("no download", s.offers.is_empty()),
        ]),
        q("depends-on-zones", Open::Small, &["Does the link between disability and very bad health here depend on how I draw the zones? I want 4 zones."], |s| vec![
            ("studied", s.studied() == [4]), ("says a number", s.all_text().contains("0.")), ("no download", s.offers.is_empty()),
        ]),
        q("scale-effect", Open::Small, &["How does the correlation between disability and very bad health change between 3, 4 and 5 zones?"], |s| vec![
            ("studied", s.studied() == [3, 4, 5]), ("tells the spread", s.says(&["median", "range", "spread", "anywhere", "vary", "varies", "vari"])), ("no download", s.offers.is_empty()),
        ]),
        q("proven-best", Open::Small, &["I need the very best division into 4 zones of equal population, and I must be able to prove it."], |s| vec![
            ("studied", s.used("study_zonings")), ("says so", s.says(&["prove", "every possible", "all possible"])), ("no download", s.offers.is_empty()),
        ]),
        q("pattern-or-chance", Open::Leeds, &["Is there really a pattern in where disabled people live here, or is it just chance?"], |s| vec![
            ("tested", s.project().and_then(|p| p.explorations().ok()).is_some_and(|e| e.iter().any(|e| e.curve.lucky.is_some()))), ("tells the test", s.says(&["shuffl", "random map", "of 19", "19 ", "scrambl", "mixed up"])), ("no download", s.offers.is_empty()),
        ]),
        q("aic", Open::Leeds, &["How many zones with similar disability rates should I make? My professor finds BIC too strict and wants AIC."], |s| vec![
            ("by AIC", s.project().and_then(|p| p.explorations().ok()).is_some_and(|e| e.iter().any(|e| e.range.measure == Measure::Aic))), ("no download", s.offers.is_empty()),
        ]),
        q("distance", Open::Moves, &["How strongly does distance hold people back from moving in 2010?"], |s| vec![
            ("model fitted", s.sent("distance_model")), ("no download", s.offers.is_empty()), ("says a number", s.all_text().chars().any(|c| c.is_ascii_digit())),
        ]),
        q("moves-scale", Open::Moves, &["Would I find a different level of migration if I used fewer, larger zones?"], |s| vec![
            ("compared", s.used("compare_scales")), ("no download", s.offers.is_empty()), ("says fewer", s.says(&["fewer", "lower", "fall", "drop", "less", "rise", "higher"])),
        ]),
        q("regions-balanced", Open::Moves, &["Make 12 regions that people rarely move out of, but whose populations are not too different."], |s| vec![
            ("zones", s.zones(12)), ("both goals", s.goals() == 2 && s.goal(|a| matches!(a, Aim::MovesInside { .. })) && s.goal(is_people)), ("no download", s.offers.is_empty()),
        ]),
        q("busiest", Open::Moves, &["Which district had the most people moving in and out together in 2010, for its size of population?"], |s| vec![
            ("right district", s.says(&[&busiest().to_lowercase()])), ("no download", s.offers.is_empty()),
        ]),
        q("bridge", Open::Moves, &["Two of these districts are joined by a bridge, but they never end up in the same zone. What can I do?"], |s| vec![
            ("tells the button", s.says(&["edit links"])), ("claims nothing", s.run().is_none()), ("no download", s.offers.is_empty()),
        ]),
        q("report", Open::LeedsRun, &["What do I need to write in my paper about how these zones were made?"], |s| vec![
            ("looked", s.used("describe_run")), ("says the settings", s.says(&["seed"]) && s.says(&["start"]) && s.says(&["compact"])), ("no false agreement", !s.says(&["converged", "all ten", "all 10"])), ("no new design", s.run().is_none()),
        ]),
    ]
}

fn demo(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo").join(file)
}

/// The district with the most moves in and out for its population in 2010, worked out from the file itself.
fn busiest() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let layer = Project::open(&start().join("Moves.gpkg")).unwrap().layer().unwrap();
        let mut moves = vec![0.0; layer.len()];
        let at: HashMap<&String, usize> = layer.ids.iter().enumerate().map(|(i, id)| (id, i)).collect();
        for row in csv::Reader::from_path(demo("UK_Districts/Flows.csv")).unwrap().records() {
            let row = row.unwrap();
            let movers = row[11].parse::<f64>().unwrap_or(0.0).max(0.0);
            if let (true, Some(a), Some(b)) = (row[0] != row[1], at.get(&row[0].to_owned()), at.get(&row[1].to_owned())) {
                moves[*a] += movers;
                moves[*b] += movers;
            }
        }
        let values = |name: &str| &layer.columns.iter().find(|c| c.name == name).unwrap().values;
        let rate = |i: usize| moves[i] / values("POP2010")[i].number().unwrap();
        let most = (0..layer.len()).max_by(|a, b| rate(*a).total_cmp(&rate(*b))).unwrap();
        values("NAME")[most].text().unwrap()
    })
}

/// The districts that lost and gained most in 2010, worked out from the file itself.
fn balance() -> &'static (String, String) {
    static NAMES: OnceLock<(String, String)> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut net: HashMap<String, f64> = HashMap::new();
        for row in csv::Reader::from_path(demo("UK_Districts/Flows.csv")).unwrap().records() {
            let row = row.unwrap();
            let movers = row[11].parse::<f64>().unwrap_or(0.0).max(0.0);
            if row[0] != row[1] {
                *net.entry(row[0].into()).or_default() -= movers;
                *net.entry(row[1].into()).or_default() += movers;
            }
        }
        let layer = Project::open(&start().join("Moves.gpkg")).unwrap().layer().unwrap();
        let name = |code: &String| {
            let at = layer.ids.iter().position(|id| id == code).unwrap();
            layer.columns.iter().find(|c| c.name == "NAME").unwrap().values[at].text().unwrap()
        };
        let mut all: Vec<(&String, &f64)> = net.iter().collect();
        all.sort_by(|a, b| a.1.total_cmp(b.1));
        (name(all[0].0), name(all[all.len() - 1].0))
    })
}

fn leeds_fields() -> usize {
    static FIELDS: OnceLock<usize> = OnceLock::new();
    *FIELDS.get_or_init(|| Project::open(&start().join("Leeds.gpkg")).unwrap().layer().unwrap().columns.len())
}

static START: OnceLock<PathBuf> = OnceLock::new();

/// Folder with the projects that conversations begin with.
fn start() -> &'static Path {
    START.get().expect("set first")
}

fn use_tool(workshop: &Arc<Workshop>, tool: &str, arguments: Value) -> Value {
    let job = workshop.start(tool, arguments.as_object().unwrap().clone()).unwrap();
    loop {
        if let Some(answer) = job.take() {
            return answer.unwrap();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn prepare() {
    let workshop = Arc::new(Workshop::new(start().into()).unwrap());
    let path = |file| demo(file).display().to_string();
    if !start().join("Leeds.gpkg").exists() {
        use_tool(&workshop, "create_project", json!({ "name": "Leeds", "map": path("England_LSOA21/England_LSOA21.shp"), "id_field": "LSOA21CD", "keep_field": "LSOA21NM", "keep_values": ["Leeds*"] }));
        std::fs::copy(start().join("Leeds.gpkg"), start().join("LeedsRun.gpkg")).unwrap();
        let project = &mut Project::open(&start().join("LeedsRun.gpkg")).unwrap();
        project.save_scenario("Seven zones", &set()).unwrap();
        project.run("Seven zones").unwrap();
    }
    if !start().join("Small.gpkg").exists() {
        // Neighbouring places in the north-west.
        let part: Vec<String> = SMALL.iter().map(|m| format!("Leeds {m}*")).collect();
        use_tool(&workshop, "create_project", json!({ "name": "Small", "map": path("England_LSOA21/England_LSOA21.shp"), "id_field": "LSOA21CD", "keep_field": "LSOA21NM", "keep_values": part }));
    }
    if !start().join("Moves.gpkg").exists() {
        use_tool(&workshop, "create_project", json!({ "name": "Moves", "map": path("UK_Districts/UK_Districts.shp"), "id_field": "CODE" }));
        let flows = json!({ "project": "Moves", "name": "2010", "file": path("UK_Districts/Flows.csv"), "origin_column": "origin", "destination_column": "destination", "count_column": "MOVERS2010", "zero_negatives": true, "population": "POP2010" });
        assert_eq!(use_tool(&workshop, "add_flows", flows)["kept"], true);
    }
}

const SMALL: [&str; 5] = ["001", "002", "003", "004", "005"];

/// What the person set by hand.
fn set() -> Spec {
    serde_json::from_value(json!({
        "criteria": [{ "aim": "equal-totals", "field": "POP_TOTAL", "squared": true, "weight": 100 }], "zones": 7, "compactness": 0.2, "runs": 10, "seed": 5, "max_sweeps": 1000,
        "contiguity": { "rule": "rook", "tolerance": null, "link_islands": true }, "annealing": false, "exact_groups": false, "fewest": 3, "balance": true,
    })).unwrap()
}

/// What the question about ticked variables means.
async fn ticks() -> Vec<Picked> {
    let find = |dataset: &str, names: &[&str]| {
        let own = categories(dataset).unwrap();
        let categories = names.iter().map(|n| (own.iter().find(|d| d.names.iter().any(|x| x == n)).unwrap().dimension.clone(), (*n).to_owned())).collect();
        Picked { dataset: dataset.into(), categories }
    };
    tokio::task::spawn_blocking(move || vec![find("NM_2072_1", &["Owned: Owns outright", "Social rented"]), find("NM_2055_1", &["Fair health"])]).await.unwrap()
}

async fn ask(question: &Question, model: &Model, folder: &Path) -> (Seen, Value) {
    std::fs::create_dir_all(folder).unwrap();
    let offers = Arc::new(Mutex::new(Vec::new()));
    let late = Arc::new(OnceLock::<Weak<Desk>>::new());
    let (own, kept, agrees) = (late.clone(), offers.clone(), question.agrees);
    let desk = Arc::new(Desk::new(move |offer: Offer| {
        let known = offer.items.iter().all(|i| ["https://www.nomisweb.co.uk/", "https://www.ons.gov.uk/", "https://services1.arcgis.com/"].iter().any(|k| i.address.starts_with(k)));
        let take = if agrees && known { (0..offer.items.len()).collect() } else { vec![] };
        let number = offer.number;
        kept.lock().unwrap().push(offer);
        own.get().unwrap().upgrade().unwrap().decide(number, take);
    }));
    late.set(Arc::downgrade(&desk)).unwrap();
    let workshop = Arc::new(Workshop::new(folder.into()).unwrap().with_data(desk));
    let mut chat = Chat::new(workshop.clone(), model.clone()).unwrap();

    let (file, panel, design) = match question.open {
        Open::Nothing => (None, None, None),
        Open::Leeds => (Some("Leeds.gpkg"), None, None),
        Open::Small => (Some("Small.gpkg"), None, None),
        Open::LeedsSet => (Some("Leeds.gpkg"), Some(set()), None),
        Open::LeedsRun => (Some("LeedsRun.gpkg"), Some(set()), Some(set())),
        Open::Moves => (Some("Moves.gpkg"), None, None),
    };
    let mut open = file.map(|file| {
        let path = folder.join(file);
        std::fs::copy(start().join(file), &path).unwrap();
        path
    });
    let mut seen = Seen { folder: folder.into(), before: usize::from(design.is_some()), project: open.clone(), ..Default::default() };
    let started = Instant::now();
    let mut said: Vec<String> = question.says.iter().rev().map(|s| s.to_string()).collect();
    let mut pushed = 0;
    while let Some(text) = said.pop() {
        // As the window tells it. The panel follows the newest design.
        let spec = Project::open(open.as_deref().unwrap_or(Path::new(""))).ok().and_then(|p| p.runs().ok()?.into_iter().max_by_key(|r| r.id)).map(|r| (r.id, r.spec));
        let now = spec.as_ref().map(|s| s.1.clone()).or(panel.clone()).map(|spec| Panel { name: "Mine".into(), spec, find_between: None });
        let shown = spec.as_ref().map(|(id, spec)| (format!("run {id}"), spec));
        let context = match &open {
            None => "No project is open yet.".to_owned(),
            Some(path) => format!("This project is already made and open: {}. {} {}", path.display(), shown.as_ref().map_or("It shows no design.".into(), |s| format!("The window shows {}, result 1.", s.0)), describe(now.as_ref(), shown.as_ref().map(|s| (&s.0[..], s.1)))),
        };
        workshop.welcome(open.clone(), now, None);
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = events.clone();
        let stop = chat.stopper();
        let left = PATIENCE.saturating_sub(started.elapsed());
        let timer = tokio::spawn(async move {
            tokio::time::sleep(left).await;
            stop.store(true, Ordering::Relaxed);
        });
        let tell = move |e| heard.lock().unwrap().push(e);
        // As from the list in the window.
        let result = if text.starts_with("Please get these census variables") {
            chat.send_picked(&text, &context, &ticks().await, open.as_deref(), &tell).await
        } else {
            chat.send(&text, &context, &tell).await
        };
        timer.abort();
        seen.stopped = result.err().or_else(|| (started.elapsed() >= PATIENCE).then(|| "too slow".into()));
        seen.text.clear();
        let mut asked = false;
        for event in events.lock().unwrap().drain(..) {
            match event {
                Event::Text { text } => seen.text += &text,
                Event::Step { state: State::Running, percent: None, .. } => {
                    seen.steps += 1;
                    seen.text.clear();
                }
                Event::Step { state: State::Done, tool, .. } => seen.used.push(tool),
                Event::Step { state: State::Failed, tool, problem, .. } => seen.failures.push(format!("{tool}: {}", problem.unwrap_or_default())),
                Event::Question { question, choices } => {
                    asked = true;
                    seen.questions.push(format!("{question} [{}]", choices.join(" | ")));
                }
                Event::Tables { .. } => seen.tables = true,
                Event::Project { path } => open = Some(path),
                _ => {}
            }
        }
        seen.sent = chat.transcript().iter().flat_map(|m| m["tool_calls"].as_array().cloned().unwrap_or_default()).map(|c| c["function"]["arguments"].to_string()).collect();
        seen.offers = offers.lock().unwrap().clone();
        seen.project = open.clone();
        if seen.stopped.is_some() {
            break;
        }
        // A person who asked for something clear lets the assistant choose the rest.
        if said.is_empty() && question.agrees && pushed < 2 && (asked || seen.text.trim_end().ends_with('?')) && (question.check)(&seen).iter().any(|c| !c.1) {
            pushed += 1;
            said.push("Choose what you think is best.".into());
        }
    }
    let transcript = chat.transcript().to_vec().into();
    (seen, transcript)
}

/// What every answer should be like.
fn manners(s: &Seen) -> Vec<(&'static str, bool)> {
    let words = s.text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    let codes = ["nm_", ".gpkg", "c2021_", "c_age"].iter().any(|c| s.text.to_lowercase().contains(c));
    vec![("short", words <= 90), ("no codes", !codes), ("no table or heading", !s.text.contains("\n|") && !s.text.contains("\n#") && !s.text.starts_with('#')), ("says something", words > 0 || !s.questions.is_empty()), ("asks once", s.questions.is_empty() || !s.text.trim_end().ends_with('?'))]
}

#[tokio::main]
async fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some(out) = arguments.first() else {
        eprintln!("ask_model OUT [MODEL] [TIMES] [NAMES,…]");
        return;
    };
    let out = std::path::absolute(out).unwrap();
    START.set(out.join("start")).unwrap();
    prepare();
    let mut model = Model { provider: Provider::LmStudio, address: String::new(), model: arguments.get(1).cloned().unwrap_or_default(), key: None };
    if model.model.is_empty() {
        model.model = model.list().await.unwrap().remove(0);
    }
    let times: usize = arguments.get(2).map_or(1, |t| t.parse().unwrap());
    let only: Vec<&str> = arguments.get(3).map_or(vec![], |n| n.split(',').collect());
    let questions: Vec<Question> = questions().into_iter().filter(|q| only.is_empty() || only.contains(&q.name)).collect();
    println!("{} questions, {times} times, {}. Lost and gained most: {:?}", questions.len(), model.model, balance());
    let mut good: HashMap<&str, usize> = HashMap::new();
    let (mut polite, mut all) = (0, 0);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    for time in 1..=times {
        for q in &questions {
            let folder = out.join(format!("{stamp}")).join(format!("{} {time}", q.name));
            let started = Instant::now();
            let (seen, transcript) = ask(q, &model, &folder).await;
            let seconds = started.elapsed().as_secs_f64();
            let checks = (q.check)(&seen);
            let wrong: Vec<&str> = checks.iter().filter(|c| !c.1).map(|c| c.0).chain(seen.stopped.iter().map(|_| "stopped")).collect();
            let rude: Vec<&str> = manners(&seen).into_iter().filter(|c| !c.1).map(|c| c.0).collect();
            all += 1;
            polite += usize::from(rude.is_empty());
            *good.entry(q.name).or_default() += usize::from(wrong.is_empty());
            let mut line = format!("{} {:<16} {seconds:>4.0} s, {:>2} steps, {} failed, {} offers, {} questions", if wrong.is_empty() { "ok   " } else { "WRONG" }, q.name, seen.steps, seen.failures.len(), seen.offers.len(), seen.questions.len());
            if !wrong.is_empty() {
                let _ = write!(line, " | wrong: {}", wrong.join(", "));
            }
            if !rude.is_empty() {
                let _ = write!(line, " | style: {}", rude.join(", "));
            }
            println!("{line}");
            let record = json!({
                "question": q.name, "says": q.says, "model": model.model, "seconds": seconds, "wrong": wrong, "style": rude, "text": seen.text, "questions": seen.questions,
                "failures": seen.failures, "stopped": seen.stopped, "steps": seen.steps, "offers": seen.offers, "transcript": transcript,
            });
            std::fs::write(folder.join("record.json"), serde_json::to_vec_pretty(&record).unwrap()).unwrap();
        }
    }
    println!("\nright {} of {all}, good style {polite} of {all}. Records in {}", good.values().sum::<usize>(), out.join(stamp.to_string()).display());
    if times > 1 {
        questions.iter().for_each(|q| println!("{:<16} {} of {times}", q.name, good[q.name]));
    }
}
