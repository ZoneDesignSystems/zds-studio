//! What the window can ask the engine to do, on the desktop and in a browser.
//! Both send a command by name with its arguments as JSON, through [`call`].

use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf, sync::{Arc, Mutex, MutexGuard}};
use zds_core::{
    Advice, Aim, Borders, Content, Control, Criterion, Crs, Error, Fields, Layer, Partition, Project, Question, Range, ReadOptions, Spec, StudySummary, advise,
    borders::border_lines,
    excel::{Sheet, is_workbook, sheets as workbook_sheets},
    flows::{Flow, FlowLook, FlowOptions, FlowSet, Kept, look_at_flows as look},
    links::listed_links,
    interaction::{Model, ModelSpec},
    migration::{Migration, Wanted},
    display::{centres, display, zone_colours},
    scales::{ScaleSpec, Scales, scale_bytes},
    project::{Exploration, JoinSummary, RunSummary, Solution, Source},
    share::{Lite, LiteKind, SmallTotals, ZoneTotals, has_fields},
    size::{largest_study_bytes, run_bytes, study_bytes},
    spec::{ContiguitySpec, LinkEdits},
    table::{Column, column, read_table},
    zonings::MOST_UNITS,
};

/// Number of zone colours defined by the window's stylesheet.
const COLOURS: usize = 8;

type Answer<T> = Result<T, String>;

#[derive(Default)]
pub struct App {
    session: Mutex<Option<Session>>,
    /// Kept apart from the session, which stays locked during a run.
    control: Mutex<Arc<Control>>,
    /// Where the maps are that come with the app.
    demos: PathBuf,
    /// The most areas and zones, where a computer's full power is out of reach.
    limits: Option<(usize, usize)>,
    /// Told how far a search has come, where nothing else can ask meanwhile.
    watcher: Option<fn(usize, usize)>,
}

struct Session {
    project: Project,
    layer: Layer,
    /// Those shown last, for saving them.
    borders: Option<Borders>,
    migration: Option<Migration>,
    /// Fitted to those flows.
    model: Option<Model>,
}

impl App {
    pub fn new(demos: PathBuf) -> Self {
        Self { demos, ..Default::default() }
    }

    pub fn with_limits(self, areas: usize, zones: usize) -> Self {
        Self { limits: Some((areas, zones)), ..self }
    }

    pub fn with_watcher(self, watcher: fn(usize, usize)) -> Self {
        Self { watcher: Some(watcher), ..self }
    }

    fn check_areas(&self, areas: usize) -> Result<(), Error> {
        match self.limits {
            Some((most, _)) if areas > most => Err(Error::Input(format!(
                "This map has {areas} areas, and the web version takes up to {most}. The desktop app has no such limit."
            ))),
            _ => Ok(()),
        }
    }

    fn check_zones(&self, zones: usize) -> Result<(), Error> {
        match self.limits {
            Some((_, most)) if zones > most => Err(Error::Input(format!(
                "The web version makes up to {most} zones. For more, open the project in the desktop app."
            ))),
            _ => Ok(()),
        }
    }

    /// Steps finished, and expected so far.
    pub fn progress(&self) -> (usize, usize) {
        let control = self.control();
        (control.finished(), control.planned())
    }

    /// Stops the search that is running, if any.
    pub fn cancel(&self) {
        self.control().cancel();
    }

    fn session(&self) -> MutexGuard<'_, Option<Session>> {
        // A panic while locked cannot leave a project half written, because
        // every change is a database transaction.
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with<T>(&self, work: impl FnOnce(&mut Session) -> Result<T, Error>) -> Answer<T> {
        let mut session = self.session();
        let session = session.as_mut().ok_or("no project is open")?;
        work(session).map_err(|e| e.to_string())
    }

    fn control(&self) -> MutexGuard<'_, Arc<Control>> {
        self.control.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fresh for each search, and set only once the session is ours.
    fn begin(&self) -> Arc<Control> {
        let control = Arc::new(Control::new(self.watcher));
        *self.control() = control.clone();
        control
    }

    fn start(&self, project: Project) -> Result<View, Error> {
        let layer = project.layer()?;
        self.check_areas(layer.len())?;
        let session = Session { project, layer, borders: None, migration: None, model: None };
        let view = view(&session, self.limits)?;
        *self.session() = Some(session);
        Ok(view)
    }
}

/// Runs a command. Its arguments are a JSON object, and so is the answer.
/// Commands may take long, so the window should not wait for them itself.
pub fn call(app: &App, name: &str, arguments: serde_json::Value) -> Answer<String> {
    // Its answer is JSON already, and large.
    if name == "map" { map(app) } else { named(app, name, arguments) }
}

macro_rules! commands {
    ($($name:ident($($argument:ident: $kind:ty),*);)*) => {
        fn named(app: &App, name: &str, arguments: serde_json::Value) -> Answer<String> {
            match name {
                $(stringify!($name) => {
                    #[derive(Deserialize)]
                    struct Arguments { $($argument: $kind),* }
                    let Arguments { $($argument),* } = serde_json::from_value(arguments).map_err(|e| format!("{name}: {e}"))?;
                    let answer = $name(app, $($argument),*)?;
                    serde_json::to_string(&answer).map_err(|e| e.to_string())
                })*
                _ => Err(format!("there is no command {name}")),
            }
        }
    };
}

commands! {
    peek_map(path: PathBuf, encoding: Option<String>);
    peek_table(path: PathBuf, sheet: Option<String>);
    sheets(path: PathBuf);
    create_project(new: NewProject);
    create_demo(path: PathBuf, demo: Demo);
    open_project(path: PathBuf);
    add_fields(path: PathBuf, sheet: Option<String>, key: Option<String>, encoding: Option<String>, fields: Vec<String>);
    pieces(contiguity: ContiguitySpec);
    links(contiguity: ContiguitySpec);
    edit_link(contiguity: ContiguitySpec, areas: (u32, u32), link: bool);
    export_links(contiguity: ContiguitySpec, path: PathBuf);
    import_links(contiguity: ContiguitySpec, path: PathBuf);
    set_link_edits(edits: LinkEdits);
    advice(criteria: Vec<Criterion>);
    graphics_card();
    run(name: String, spec: Spec);
    explore(name: String, spec: Spec, range: Range);
    solutions(run: i64);
    zoning(run: i64, rank: i64);
    export(run: i64, rank: i64, content: Content, path: PathBuf);
    revealing_totals(run: i64, rank: i64, least: f64);
    copy_project(full: Option<PathBuf>, lite: Option<PathBuf>, options: Lite);
    count(spec: Spec, most: Option<usize>);
    study(name: String, spec: Spec, most: Option<usize>, question: Question);
    study_zoning(study: i64, kept: String);
    export_study(study: i64, path: PathBuf);
    borders(run: Option<i64>, study: Option<i64>, percent: usize, effort: u64);
    save_borders(path: PathBuf);
    look_at_flows(path: PathBuf, options: FlowOptions);
    add_flows(name: String, path: PathBuf, options: FlowOptions, replace: bool);
    field_uses();
    remove_fields(names: Vec<String>);
    remove_flows(name: String);
    set_flow_population(name: String, population: Option<String>);
    migration(wanted: Wanted);
    largest_flows(most: usize, place: Option<u32>);
    save_migration(content: MigrationContent, path: PathBuf);
    distance_model(spec: ModelSpec);
    save_distance_model(pairs: bool, path: PathBuf);
    compare_scales(spec: ScaleSpec);
    remove_scale(id: i64);
    export_scale(id: i64, every: bool, path: PathBuf);
}

#[derive(Serialize)]
struct View {
    path: PathBuf,
    areas: usize,
    crs: Option<String>,
    fields: Vec<FieldView>,
    sources: Vec<Source>,
    /// Text encoding given for the project's own map.
    map_encoding: Option<String>,
    scenarios: Vec<Scenario>,
    runs: Vec<RunSummary>,
    explorations: Vec<Exploration>,
    /// Studies of all possible zonings.
    studies: Vec<StudySummary>,
    /// Whether the map is small enough for one.
    can_study: bool,
    /// The most zones that designs may have, if there is a limit.
    most_zones: Option<usize>,
    /// Set for a lite copy, which came without source data.
    lite: Option<LiteKind>,
    /// Roughly how much each start of a run adds to the project file, and the
    /// most that a study can add for one number of zones.
    start_bytes: u64,
    study_bytes: u64,
    /// Links edited by hand, for new designs.
    link_edits: LinkEdits,
    /// Migration flows.
    flows: Vec<FlowSet>,
    /// Comparisons of indicators over numbers of zones.
    scales: Vec<Scales>,
    /// What 1,000 zonings add to the project file.
    scale_bytes: u64,
}

#[derive(Serialize)]
struct FieldView {
    name: String,
    /// Areas without a usable number; a field needs none to be used.
    not_numeric: usize,
    total: f64,
    unique: bool,
}

#[derive(Serialize)]
struct Scenario {
    name: String,
    spec: Spec,
}

fn view(session: &Session, limits: Option<(usize, usize)>) -> Result<View, Error> {
    let project = &session.project;
    Ok(View {
        path: project.path().to_owned(),
        areas: session.layer.len(),
        crs: session.layer.crs.as_ref().map(Crs::label),
        fields: fields(&session.layer.columns),
        sources: project.sources()?,
        map_encoding: project.map_encoding()?,
        scenarios: project.scenarios()?.into_iter().map(|(name, spec)| Scenario { name, spec }).collect(),
        runs: project.runs()?,
        explorations: project.explorations()?,
        studies: project.studies()?,
        can_study: session.layer.len() <= MOST_UNITS,
        most_zones: limits.map(|l| l.1),
        lite: project.lite()?,
        link_edits: project.link_edits()?,
        flows: project.flow_sets()?,
        scales: project.scales()?,
        scale_bytes: scale_bytes(1000, true),
        start_bytes: run_bytes(session.layer.len(), 1),
        study_bytes: largest_study_bytes(session.layer.len()),
    })
}

fn fields(columns: &[Column]) -> Vec<FieldView> {
    columns
        .iter()
        .map(|c| {
            let mut seen = HashSet::new();
            FieldView {
                name: c.name.clone(),
                not_numeric: c.values.iter().filter(|v| v.number().is_none()).count(),
                total: c.values.iter().filter_map(|v| v.number()).sum(),
                unique: c.values.iter().all(|v| v.text().is_some_and(|t| seen.insert(t))),
            }
        })
        .collect()
}

#[derive(Serialize)]
struct Peek {
    rows: usize,
    crs: Option<String>,
    fields: Vec<FieldView>,
}

fn peek_map(app: &App, path: PathBuf, encoding: Option<String>) -> Answer<Peek> {
    let layer = Layer::read(&path, &ReadOptions { encoding, ..Default::default() }).map_err(|e| e.to_string())?;
    app.check_areas(layer.len()).map_err(|e| e.to_string())?;
    Ok(Peek { rows: layer.len(), crs: layer.crs.as_ref().map(Crs::label), fields: fields(&layer.columns) })
}

fn peek_table(_: &App, path: PathBuf, sheet: Option<String>) -> Answer<Peek> {
    let table = read_table(&path, sheet.as_deref()).map_err(|e| e.to_string())?;
    Ok(Peek { rows: table.first().map_or(0, |c| c.values.len()), crs: None, fields: fields(&table) })
}

/// The sheets of an Excel workbook, and none for other files.
fn sheets(_: &App, path: PathBuf) -> Answer<Vec<Sheet>> {
    if is_workbook(&path) { workbook_sheets(&path).map_err(|e| e.to_string()) } else { Ok(vec![]) }
}

#[derive(Deserialize)]
struct NewProject {
    path: PathBuf,
    map: PathBuf,
    id_field: Option<String>,
    encoding: Option<String>,
    crs: Option<String>,
    fields: Vec<String>,
}

fn create_project(app: &App, new: NewProject) -> Answer<View> {
    let create = || {
        let crs = new.crs.as_deref().map(Crs::parse).transpose()?;
        let options = ReadOptions { id_field: new.id_field, encoding: new.encoding, crs, only: None };
        app.start(Project::create(&new.path, &new.map, &options, &Fields::Named(new.fields))?)
    };
    create().map_err(|e: Error| e.to_string())
}

/// The maps that come with the app.
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Demo {
    /// Census counts for small areas of England.
    Zones,
    /// Flows between districts of the United Kingdom.
    Migration,
}

/// Makes a project from a map that comes with the app.
fn create_demo(app: &App, path: PathBuf, demo: Demo) -> Answer<View> {
    let (folder, name, id) = match demo {
        Demo::Zones => ("England_LSOA21", "England_LSOA21.shp", "LSOA21CD"),
        Demo::Migration => ("UK_Districts", "UK_Districts.shp", "CODE"),
    };
    let folder = app.demos.join(folder);
    let options = ReadOptions { id_field: Some(id.into()), ..Default::default() };
    let create = || {
        let mut project = Project::create(&path, &folder.join(name), &options, &Fields::All)?;
        if demo == Demo::Migration {
            for year in 2001..=2010 {
                let options = FlowOptions {
                    origin: Some("origin".into()),
                    destination: Some("destination".into()),
                    movers: Some(format!("MOVERS{year}")),
                    zero_negatives: true,
                    population: Some(format!("POP{year}")),
                    ..Default::default()
                };
                project.add_flows(&year.to_string(), &folder.join("Flows.csv"), &options, false)?;
            }
        }
        app.start(project)
    };
    create().map_err(|e: Error| e.to_string())
}

fn open_project(app: &App, path: PathBuf) -> Answer<View> {
    Project::open(&path).and_then(|p| app.start(p)).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct Joined {
    view: View,
    summary: JoinSummary,
}

fn add_fields(
    app: &App,
    path: PathBuf,
    sheet: Option<String>,
    key: Option<String>,
    encoding: Option<String>,
    fields: Vec<String>,
) -> Answer<Joined> {
    app.with(|session| {
        let summary = session.project.add_sheet(&path, sheet.as_deref(), key.as_deref(), encoding.as_deref(), &Fields::Named(fields))?;
        session.layer = session.project.layer()?;
        Ok(Joined { view: view(session, app.limits)?, summary })
    })
}

/// The map as JSON text: shapes in longitude and latitude, and area ids.
fn map(app: &App) -> Answer<String> {
    app.with(|session| {
        let shown = display(&session.layer)?;
        let ids = serde_json::to_string(&session.layer.ids).expect("ids are text");
        let centres = serde_json::to_string(&centres(&session.layer)?).expect("centres are numbers");
        Ok(format!(
            r#"{{"located":{},"bounds":{:?},"ids":{ids},"centres":{centres},"geojson":{}}}"#,
            shown.located, shown.bounds, shown.geojson
        ))
    })
}

#[derive(Serialize)]
struct Pieces {
    pieces: usize,
    isolated: usize,
    /// Pairs of neighbours.
    links: usize,
}

/// How many separate pieces and pairs of neighbours the map has under these contiguity settings.
fn pieces(app: &App, contiguity: ContiguitySpec) -> Answer<Pieces> {
    app.with(|session| {
        let (graph, _) = session.project.graph(&contiguity, &session.layer)?;
        let pieces = graph.components();
        Ok(Pieces { pieces: pieces.len(), isolated: pieces.iter().filter(|p| p.len() == 1).count(), links: graph.edge_count() })
    })
}

/// Every pair of neighbours: the two areas, and 0 for a shared border, 1 for an
/// island linked automatically and 2 for a link by hand.
fn links(app: &App, contiguity: ContiguitySpec) -> Answer<Vec<(u32, u32, u8)>> {
    app.with(|session| {
        let (graph, links) = session.project.graph(&contiguity, &session.layer)?;
        let listed = listed_links(&graph, &links, &contiguity.edits, &session.layer);
        Ok(listed.into_iter().map(|(a, b, _, kind)| (a, b, kind as u8)).collect())
    })
}

/// Links two areas, or removes the link between them, and saves the change.
fn edit_link(app: &App, contiguity: ContiguitySpec, areas: (u32, u32), link: bool) -> Answer<LinkEdits> {
    app.with(|session| session.project.edit_link(&contiguity, &session.layer, areas, link))
}

/// Saves every pair of neighbours as a CSV table.
fn export_links(app: &App, contiguity: ContiguitySpec, path: PathBuf) -> Answer<()> {
    app.with(|session| session.project.export_links(&contiguity, &session.layer, &path))
}

/// Gives the map just the links in a CSV table.
fn import_links(app: &App, contiguity: ContiguitySpec, path: PathBuf) -> Answer<LinkEdits> {
    app.with(|session| session.project.import_links(&contiguity, &session.layer, &path))
}

/// Replaces all links edited by hand, for going back.
fn set_link_edits(app: &App, edits: LinkEdits) -> Answer<()> {
    app.with(|session| session.project.save_link_edits(&edits))
}

/// Overlapping and skewed criteria. Unfinished ones are passed over.
fn advice(app: &App, criteria: Vec<Criterion>) -> Answer<Advice> {
    app.with(|session| Ok(advise(&session.layer, &criteria)))
}

/// Name of the graphics card that searches could use, if any.
fn graphics_card(_: &App) -> Answer<Option<String>> {
    Ok(zds_core::graphics_card())
}

#[derive(Serialize)]
struct Finished {
    run: i64,
    view: View,
}

/// Saves the scenario and runs it. `None` means the user cancelled.
fn run(app: &App, name: String, spec: Spec) -> Answer<Option<Finished>> {
    app.with(|session| {
        app.check_zones(spec.zones)?;
        let control = app.begin();
        session.project.save_scenario(name.trim(), &spec)?;
        match session.project.run_with(name.trim(), &control) {
            Ok(run) => Ok(Some(Finished { run, view: view(session, app.limits)? })),
            Err(Error::Cancelled) => Ok(None),
            Err(e) => Err(e),
        }
    })
}

/// Saves the scenario and tries a range of zone numbers for it. `None` means
/// the user cancelled.
fn explore(app: &App, name: String, spec: Spec, range: Range) -> Answer<Option<View>> {
    app.with(|session| {
        app.check_zones(range.highest)?;
        let control = app.begin();
        session.project.save_scenario(name.trim(), &spec)?;
        match session.project.explore(name.trim(), &range, &control) {
            Ok(_) => Ok(Some(view(session, app.limits)?)),
            Err(Error::Cancelled) => Ok(None),
            Err(e) => Err(e),
        }
    })
}

fn solutions(app: &App, run: i64) -> Answer<Vec<Solution>> {
    app.with(|session| session.project.solutions(run))
}

#[derive(Serialize)]
struct Zoning {
    /// Zone of each area, from 0, in map order.
    zone_of: Vec<u32>,
    /// Colour number of each zone.
    colours: Vec<u8>,
    /// Column headings of `rows`, which has one row per zone.
    headings: Vec<String>,
    rows: Vec<Vec<f64>>,
    criteria: Vec<Achieved>,
}

/// What a zoning achieves on one criterion.
#[derive(Serialize)]
struct Achieved {
    label: String,
    /// Share of the total weight.
    weight: f64,
    /// Score as a share of what random zonings score; absent in old runs. For
    /// squared gaps it is the root, so that it speaks of the gaps themselves.
    relative: Option<f64>,
    /// Share of the gain over random zonings that the goal could have alone.
    reached: Option<f64>,
    detail: String,
}

fn zoning(app: &App, run: i64, rank: i64) -> Answer<Zoning> {
    app.with(|session| {
        let summary = session.project.runs()?.into_iter().find(|r| r.id == run);
        let spec = summary.ok_or_else(|| Error::Input(format!("there is no run {run}")))?.spec;
        let zone_of: Vec<u32> = session.project.zoning(run, rank)?.into_iter().map(|(_, z)| z - 1).collect();
        let relative = session.project.relative_scores(run, rank)?;
        let alone = session.project.best_alone(run)?;
        if !has_fields(&session.layer, &spec) {
            let totals = session.project.stored_totals(run, rank, spec.zones)?;
            return without_fields(session, &spec, zone_of, relative, alone, totals);
        }
        achieved(session, &spec, zone_of, relative, alone)
    })
}

/// As [`achieved`], for a lite copy: without the fields that the goals need,
/// but perhaps with totals of the zones.
fn without_fields(session: &mut Session, spec: &Spec, zone_of: Vec<u32>, relative: Vec<f64>, alone: Vec<f64>, totals: Option<ZoneTotals>) -> Result<Zoning, Error> {
    let (_, graph) = session.project.contiguity(&spec.contiguity, &session.layer)?;
    let colours = zone_colours(&graph, &zone_of, spec.zones, COLOURS);
    let total = |name: &str| {
        let found = totals.iter().flatten().find(|t| t.0.eq_ignore_ascii_case(name));
        found.cloned().ok_or_else(|| Error::Input(format!("this project has no totals of {name}")))
    };
    let shown = Spec { criteria: if totals.is_some() { spec.criteria.clone() } else { vec![] }, ..spec.clone() };
    let flows = session.project.flows_for(spec)?;
    let (headings, rows) = describe(&shown, &zone_of, &total, &flows)?;
    let whole: f64 = spec.criteria.iter().map(|c| c.weight).sum();
    let criteria = spec.criteria.iter().enumerate().map(|(i, c)| {
        let detail = match c.aim.flows() {
            Some(name) => moves_detail(&moves_kept(&flows, name, &zone_of, spec.zones)?),
            None => "Source data not included".into(),
        };
        let (relative, reached) = gains(&c.aim, relative.get(i), alone.get(i));
        Ok(Achieved { label: c.aim.to_string(), weight: c.weight / whole, relative, reached, detail })
    });
    let criteria = criteria.collect::<Result<_, Error>>()?;
    Ok(Zoning { zone_of, colours, headings, rows, criteria })
}

/// What a goal achieved: its score as a share of random, and its part of the
/// gain that it could have alone.
fn gains(aim: &Aim, relative: Option<&f64>, alone: Option<&f64>) -> (Option<f64>, Option<f64>) {
    let shown = |v: &f64| if matches!(aim, Aim::EqualTotals { squared: true, .. }) { v.sqrt() } else { *v };
    let (relative, alone) = (relative.map(shown), alone.map(shown));
    // A goal that zones hardly affect has nothing to reach.
    let reached = relative.zip(alone).filter(|(_, a)| *a < 0.99).map(|(r, a)| (1.0 - r) / (1.0 - a));
    (relative, reached)
}

/// How well zones keep the moves that a goal counts.
fn moves_kept(flows: &[(String, Vec<Flow>)], name: &str, zone_of: &[u32], zones: usize) -> Result<Kept, Error> {
    let found = flows.iter().find(|f| f.0 == name).ok_or_else(|| Error::Input(format!("this project has no flows called {name}")))?;
    Ok(Kept::new(&found.1, zone_of, zones))
}

fn moves_detail(kept: &Kept) -> String {
    let (inside, expected) = kept.shares();
    format!("{:.1}% of moves between areas stay inside zones, where chance would give {:.1}%", 100.0 * inside, 100.0 * expected)
}

/// Everything the window shows about one zoning.
fn achieved(session: &mut Session, spec: &Spec, zone_of: Vec<u32>, relative: Vec<f64>, alone: Vec<f64>) -> Result<Zoning, Error> {
    let (_, graph) = session.project.contiguity(&spec.contiguity, &session.layer)?;
    let colours = zone_colours(&graph, &zone_of, spec.zones, COLOURS);
    session.layer.flows = session.project.flows_for(spec)?;
    let layer = &session.layer;
    let total = |name: &str| Ok((column(&layer.columns, name)?.name.clone(), zone_totals(layer, name, spec, &zone_of)?));
    let (headings, rows) = describe(spec, &zone_of, &total, &layer.flows)?;
    let objective = spec.objective(&session.layer)?;
    let partition = Partition::new(&graph, zone_of.clone(), spec.zones)?;
    let (scores, whole) = (partition.scores(&objective), objective.one_zone());
    let mut criteria = Vec::new();
    for (i, criterion) in spec.criteria.iter().enumerate() {
        let detail = match &criterion.aim {
            Aim::EqualTotals { field, .. } => {
                let gaps = gaps(&zone_totals(&session.layer, field, spec, &zone_of)?);
                let average = gaps.iter().map(|g| g.abs()).sum::<f64>() / gaps.len() as f64;
                let largest = gaps.iter().fold(0.0, |a: f64, g| a.max(g.abs()));
                format!("{average:.1}% average gap from equal size; largest {largest:.1}%")
            }
            Aim::MovesInside { flows, .. } => moves_detail(&moves_kept(&session.layer.flows, flows, &zone_of, spec.zones)?),
            _ if whole[i] > 0.0 => {
                format!("{:.0}% of the differences are between zones, not inside them", 100.0 * (1.0 - scores[i] / whole[i]))
            }
            _ => "No differences to explain".into(),
        };
        let (relative, reached) = gains(&criterion.aim, relative.get(i), alone.get(i));
        criteria.push(Achieved {
            label: criterion.aim.to_string(),
            weight: objective.weights()[i],
            relative,
            reached,
            detail,
        });
    }
    Ok(Zoning { zone_of, colours, headings, rows, criteria })
}

fn zone_totals(layer: &Layer, field: &str, spec: &Spec, zone_of: &[u32]) -> Result<Vec<f64>, Error> {
    let mut sums = vec![0.0; spec.zones];
    layer.numbers(field)?.iter().zip(zone_of).for_each(|(v, &z)| sums[z as usize] += v);
    Ok(sums)
}

/// Percentage by which each total differs from their mean.
fn gaps(totals: &[f64]) -> Vec<f64> {
    let mean = totals.iter().sum::<f64>() / totals.len() as f64;
    totals.iter().map(|t| 100.0 * (t - mean) / mean).collect()
}

/// Finds the full name of a field and its total for each zone.
type NamedTotal<'a> = dyn Fn(&str) -> Result<(String, Vec<f64>), Error> + 'a;

/// Figures for each zone that suit the run's criteria.
fn describe(spec: &Spec, zone_of: &[u32], named: &NamedTotal, flows: &[(String, Vec<Flow>)]) -> Result<(Vec<String>, Vec<Vec<f64>>), Error> {
    let total = |name: &str| named(name).map(|t| t.1);
    let proper = |name: &str| named(name).map(|t| t.0);
    let ratio = |a: &[f64], b: &[f64], times: f64| -> Vec<f64> {
        a.iter().zip(b).map(|(a, b)| if *b > 0.0 { times * a / b } else { 0.0 }).collect()
    };
    let mut areas = vec![0.0; spec.zones];
    zone_of.iter().for_each(|&z| areas[z as usize] += 1.0);
    let several = spec.criteria.iter().filter(|c| matches!(c.aim, Aim::EqualTotals { .. })).count() > 1;
    let mut table = vec![("Areas".to_owned(), areas.clone())];
    for criterion in &spec.criteria {
        let columns = match &criterion.aim {
            Aim::EqualTotals { field, .. } => {
                let (name, sums) = (proper(field)?, total(field)?);
                let gap = if several { format!("{name} gap %") } else { "Gap %".into() };
                let gaps = gaps(&sums);
                vec![(name, sums), (gap, gaps)]
            }
            Aim::SimilarValues { field, per: None, .. } => {
                vec![(format!("Mean {}", proper(field)?), ratio(&total(field)?, &areas, 1.0))]
            }
            Aim::SimilarValues { field, per: Some(per), .. } => {
                vec![(format!("{} per {}", proper(field)?, proper(per)?), ratio(&total(field)?, &total(per)?, 1.0))]
            }
            Aim::SimilarRates { cases, population, .. } => {
                let (o, b) = (total(cases)?, total(population)?);
                let (cases, population) = (proper(cases)?, proper(population)?);
                let rate = ratio(&o, &b, 1000.0);
                let heading = format!("{cases} per 1,000 {population}");
                vec![(cases, o), (population, b), (heading, rate)]
            }
            Aim::MovesInside { flows: name, .. } => {
                let kept = moves_kept(flows, name, zone_of, spec.zones)?;
                vec![
                    (format!("Stay % of those leaving areas, {name}"), ratio(&kept.inside, &kept.out, 100.0)),
                    (format!("From the zone % of those reaching areas, {name}"), ratio(&kept.inside, &kept.into, 100.0)),
                ]
            }
        };
        // Criteria can share fields; each is shown once.
        for (heading, values) in columns {
            if table.iter().all(|(h, _)| *h != heading) {
                table.push((heading, values));
            }
        }
    }
    let rows = (0..spec.zones).map(|z| table.iter().map(|(_, c)| c[z]).collect()).collect();
    Ok((table.into_iter().map(|(h, _)| h).collect(), rows))
}

fn export(app: &App, run: i64, rank: i64, content: Content, path: PathBuf) -> Answer<()> {
    app.with(|session| session.project.export(run, rank, content, &path))
}

#[derive(Serialize)]
struct Revealing {
    small: Vec<SmallTotals>,
    /// Zones with only one area.
    single: usize,
}

/// What totals of a result's zones could give away.
fn revealing_totals(app: &App, run: i64, rank: i64, least: f64) -> Answer<Revealing> {
    app.with(|session| {
        let project = &session.project;
        Ok(Revealing { small: project.small_totals(run, rank, least)?, single: project.single_areas(run, rank)? })
    })
}

/// Copies the project in full, without its source data, or both.
fn copy_project(app: &App, full: Option<PathBuf>, lite: Option<PathBuf>, options: Lite) -> Answer<()> {
    app.with(|session| {
        // Both names are checked before anything is written.
        full.iter().chain(&lite).try_for_each(|path| session.project.check_copy(path))?;
        full.iter().try_for_each(|path| session.project.copy_full(path))?;
        lite.iter().try_for_each(|path| session.project.copy_lite(path, &options))
    })
}

#[derive(Serialize)]
struct Counted {
    /// As text since it may be huge, or `None` if the map is too wide to count them.
    zonings: Option<String>,
    /// Roughly how much a study adds to the project file.
    bytes: u64,
}

/// How many zonings there can be for each number of zones up to `most`. `None`
/// means that the user cancelled.
fn count(app: &App, spec: Spec, most: Option<usize>) -> Answer<Option<Vec<Counted>>> {
    app.with(|session| {
        let control = app.begin();
        let mut counts = Vec::new();
        for zones in spec.zones..=most.unwrap_or(spec.zones) {
            match session.project.count_zonings(&Spec { zones, ..spec.clone() }, &control) {
                Err(Error::Cancelled) => return Ok(None),
                found => {
                    let found = found?;
                    let bytes = study_bytes(session.layer.len(), found);
                    counts.push(Counted { zonings: found.map(|c| c.to_string()), bytes });
                }
            }
        }
        Ok(Some(counts))
    })
}

#[derive(Serialize)]
struct Studied {
    study: i64,
    view: View,
}

/// Saves the scenario and studies all zonings it can have, also for each larger
/// number of zones up to `most`. `None` means the user cancelled.
fn study(app: &App, name: String, spec: Spec, most: Option<usize>, question: Question) -> Answer<Option<Studied>> {
    app.with(|session| {
        app.check_zones(most.unwrap_or(0).max(spec.zones))?;
        let control = app.begin();
        session.project.save_scenario(name.trim(), &spec)?;
        match session.project.study_scales(name.trim(), most, &question, &control) {
            Ok(studies) => Ok(Some(Studied { study: studies[0], view: view(session, app.limits)? })),
            Err(Error::Cancelled) => Ok(None),
            Err(e) => Err(e),
        }
    })
}

/// One of the zonings that a study kept, such as `best` or `lowest pearson`.
fn study_zoning(app: &App, study: i64, kept: String) -> Answer<Zoning> {
    app.with(|session| {
        let found = session.project.studies()?.into_iter().find(|s| s.id == study);
        let spec = found.ok_or_else(|| Error::Input(format!("there is no study {study}")))?.spec;
        let zone_of = session.project.study_zoning(study, &kept, 1)?;
        if !has_fields(&session.layer, &spec) {
            return without_fields(session, &spec, zone_of, vec![], vec![], None);
        }
        achieved(session, &spec, zone_of, vec![], vec![])
    })
}

fn export_study(app: &App, study: i64, path: PathBuf) -> Answer<()> {
    app.with(|session| session.project.export_study(study, &path))
}

#[derive(Serialize)]
struct BordersView {
    #[serde(flatten)]
    borders: Borders,
    /// GeoJSON with a line for each of them.
    lines: serde_json::Value,
}

/// How certain borders are, by a study or estimated for a run. `None` means that
/// the study does not say, or that the user made another choice meanwhile.
fn borders(app: &App, run: Option<i64>, study: Option<i64>, percent: usize, effort: u64) -> Answer<Option<BordersView>> {
    app.with(|session| {
        let control = app.begin();
        let found = match (run, study) {
            (Some(run), _) => match session.project.run_borders(run, percent, effort, &control) {
                Err(Error::Cancelled) => None,
                found => Some(found?),
            },
            (_, Some(study)) => session.project.study_borders(study, percent)?,
            _ => None,
        };
        session.borders = found.clone();
        let Some(borders) = found else { return Ok(None) };
        let (_, lines) = border_lines(&session.layer, &borders)?;
        let lines = serde_json::from_str(&lines).expect("the lines are valid JSON");
        Ok(Some(BordersView { borders, lines }))
    })
}

/// Saves the borders that were shown last.
fn save_borders(app: &App, path: PathBuf) -> Answer<()> {
    app.with(|session| match &session.borders {
        Some(borders) => session.project.export_borders(borders, &path),
        None => Err(Error::Input("no borders are shown".into())),
    })
}

#[derive(Serialize)]
struct FlowPeek {
    #[serde(flatten)]
    look: FlowLook,
    /// What needs a decision before the flows can be kept.
    problems: Vec<String>,
}

/// What a file of flows holds. Nothing is kept yet.
fn look_at_flows(app: &App, path: PathBuf, options: FlowOptions) -> Answer<FlowPeek> {
    app.with(|session| {
        let look = look(&path, &session.layer, &options)?;
        let problems = look.report.as_ref().map(|r| r.problems(&options)).unwrap_or_default();
        Ok(FlowPeek { look, problems })
    })
}

fn add_flows(app: &App, name: String, path: PathBuf, options: FlowOptions, replace: bool) -> Answer<View> {
    app.with(|session| {
        session.project.add_flows(&name, &path, &options, replace)?;
        view(session, app.limits)
    })
}

/// What each field is needed for. Fields that nothing needs are left out.
fn field_uses(app: &App) -> Answer<Vec<(String, String)>> {
    app.with(|session| session.project.field_uses())
}

fn remove_fields(app: &App, names: Vec<String>) -> Answer<View> {
    app.with(|session| {
        session.project.remove_fields(&names)?;
        session.layer = session.project.layer()?;
        view(session, app.limits)
    })
}

fn remove_flows(app: &App, name: String) -> Answer<View> {
    app.with(|session| {
        session.project.remove_flows(&name)?;
        view(session, app.limits)
    })
}

/// Chooses the field with the people that the rates of a set are for.
fn set_flow_population(app: &App, name: String, population: Option<String>) -> Answer<View> {
    app.with(|session| {
        session.project.set_flow_population(&name, population)?;
        view(session, app.limits)
    })
}

/// Indicators of areas or zones. They stay at hand for arrows and for saving.
fn migration(app: &App, wanted: Wanted) -> Answer<Migration> {
    app.with(|session| {
        let found = session.project.migration(&wanted)?;
        session.migration = Some(found.clone());
        session.model = None;
        Ok(found)
    })
}

fn shown(session: &Session) -> Result<&Migration, Error> {
    session.migration.as_ref().ok_or_else(|| Error::Input("no migration indicators are shown".into()))
}

/// The largest flows as origin, destination, movers, and movers the other way.
fn largest_flows(app: &App, most: usize, place: Option<u32>) -> Answer<Vec<(u32, u32, f64, f64)>> {
    app.with(|session| Ok(shown(session)?.largest(most, place)))
}

#[derive(Deserialize)]
#[serde(tag = "content", rename_all = "kebab-case")]
enum MigrationContent {
    System,
    Places { long: bool },
    Flows { most: Option<usize>, place: Option<u32> },
}

/// Saves the indicators or flows that were shown last.
fn save_migration(app: &App, content: MigrationContent, path: PathBuf) -> Answer<()> {
    app.with(|session| {
        let found = shown(session)?;
        match content {
            MigrationContent::System => session.project.export_system(found, &path),
            MigrationContent::Places { long } => session.project.export_places(found, long, &path),
            MigrationContent::Flows { most, place } => session.project.export_flows(found, most, place, &path),
        }
    })
}

#[derive(Serialize)]
struct ModelView {
    #[serde(flatten)]
    model: Model,
    /// Pairs with many more movers than the model has, and with many fewer.
    more: Vec<(u32, u32, f64, f64)>,
    fewer: Vec<(u32, u32, f64, f64)>,
}

/// Fits the distance model to the flows shown last. `None` means the user cancelled.
fn distance_model(app: &App, spec: ModelSpec) -> Answer<Option<ModelView>> {
    app.with(|session| {
        let control = app.begin();
        let model = match session.project.interaction(shown(session)?, spec, &control) {
            Err(Error::Cancelled) => return Ok(None),
            found => found?,
        };
        session.model = Some(model.clone());
        let [more, fewer] = model.gaps(5);
        Ok(Some(ModelView { model, more, fewer }))
    })
}

/// Saves the model shown last: its fit and factors, or every pair of places.
fn save_distance_model(app: &App, pairs: bool, path: PathBuf) -> Answer<()> {
    app.with(|session| {
        let model = session.model.as_ref().ok_or_else(|| Error::Input("no distance model is shown".into()))?;
        let found = shown(session)?;
        if pairs { session.project.export_predicted(found, model, &path) } else { session.project.export_model(found, model, &path) }
    })
}

/// Compares many zonings with different numbers of zones, and stores what was
/// found. `None` means the user cancelled.
fn compare_scales(app: &App, spec: ScaleSpec) -> Answer<Option<View>> {
    app.with(|session| {
        let control = app.begin();
        match session.project.compare_scales(&spec, &control) {
            Ok(_) => Ok(Some(view(session, app.limits)?)),
            Err(Error::Cancelled) => Ok(None),
            Err(e) => Err(e),
        }
    })
}

fn remove_scale(app: &App, id: i64) -> Answer<View> {
    app.with(|session| {
        session.project.remove_scale(id)?;
        view(session, app.limits)
    })
}

/// Saves the spread at each number of zones or, with `every`, all values.
fn export_scale(app: &App, id: i64, every: bool, path: PathBuf) -> Answer<()> {
    app.with(|session| session.project.export_scale(id, every, &path))
}
