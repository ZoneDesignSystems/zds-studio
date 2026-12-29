use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::{collections::HashSet, fs, path::{Path, PathBuf}, time::Instant};
use zds_core::{Aim, Codes, Content, ContiguitySpec, Control, Criterion, Crs, Curve, Fields, Graph, Layer, Measure, Only, Project, Question, Range, ReadOptions, Rule, SourceState, Spec, StudySummary, Variable, Variety, design, explore, fingerprint, graphics_card, flows::{Kept, FlowOptions, FlowReport, read_flows}, interaction::{Decay, ModelSpec}, migration::{Places, Wanted}, scales::{Compared, ScaleSpec, Scales}, share::Lite, spec::{LinkEdits, Links}, suggest};

/// Automated zone design: group small areas into contiguous zones.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Describe a map: units, fields, contiguity and separate pieces.
    Info(MapArgs),
    /// Write the contiguity list as CSV.
    Contiguity {
        #[command(flatten)]
        map: MapArgs,
        #[arg(long, short)]
        output: PathBuf,
    },
    /// Design zones straight from a map file, without a project.
    Zone {
        #[command(flatten)]
        map: MapArgs,
        #[command(flatten)]
        design: DesignArgs,
        /// Output CSV (AreaID,ZoneID). Run details go beside it as .json.
        #[arg(long, short)]
        output: PathBuf,
    },
    /// Offer the tools of ZDS Studio to an AI program, by the Model Context
    /// Protocol (MCP). The AI program starts this command by itself.
    Mcp {
        /// Folder for the projects that the agent makes. `ZDS Studio` in your documents, if left out.
        #[arg(long)]
        folder: Option<PathBuf>,
    },
    /// Work with a project: one .gpkg file holding data, settings and results.
    #[command(subcommand)]
    Project(ProjectCommand),
}

#[derive(Args)]
struct ScalesArgs {
    project: PathBuf,
    /// Name of the flows.
    #[arg(long)]
    flows: String,
    /// Field with the people that rates are for. The one kept with the flows is
    /// used if this is not given.
    #[arg(long)]
    population: Option<String>,
    #[command(flatten)]
    contiguity: ContiguityArgs,
    /// Fewest zones.
    #[arg(long, default_value_t = 10)]
    from: usize,
    /// Most zones; the number of areas if not given.
    #[arg(long)]
    to: Option<usize>,
    /// Difference between one number of zones and the next.
    #[arg(long, default_value_t = 10)]
    step: usize,
    /// Random zonings for each number of zones.
    #[arg(long, default_value_t = 200)]
    zonings: usize,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Compare all zonings of these runs, and not random ones.
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["from", "to", "step", "zonings", "seed"])]
    runs: Vec<i64>,
    /// Also fit the distance model to every zoning.
    #[arg(long, value_enum)]
    model: Option<DecayKind>,
    /// Model moves inside zones too.
    #[arg(long, requires = "model")]
    inside: bool,
    /// Take the statistically most likely beta, not the one that gives the mean
    /// distance moved as in ASPIC. Only the power decay differs.
    #[arg(long, requires = "model")]
    most_likely: bool,
    /// Fewest movers that connect two zones.
    #[arg(long, default_value_t = 1.0)]
    least: f64,
    /// Also save the spread for each number of zones to this .csv file.
    #[arg(long, short)]
    output: Option<PathBuf>,
    /// Also save the values of every zoning to this .csv file.
    #[arg(long, value_name = "FILE")]
    values: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum DecayKind {
    /// distance^-beta
    Power,
    /// exp(-beta × distance)
    Exponential,
}

#[derive(Subcommand)]
enum ProjectCommand {
    /// Create a project by copying in a map.
    New {
        project: PathBuf,
        /// Map to copy in (.shp, .geojson or .parquet).
        #[arg(long)]
        map: PathBuf,
        #[command(flatten)]
        read: ReadArgs,
        #[command(flatten)]
        fields: FieldArgs,
    },
    /// Add fields from a CSV or Excel table, or a map file.
    Join {
        project: PathBuf,
        file: PathBuf,
        /// Sheet of an Excel workbook, if it has several.
        #[arg(long)]
        sheet: Option<String>,
        /// Field that holds the area identifiers. Not needed for the project's
        /// own map file while it is unchanged.
        #[arg(long)]
        key: Option<String>,
        /// Text encoding of a shapefile that does not declare one.
        #[arg(long)]
        encoding: Option<String>,
        #[command(flatten)]
        fields: FieldArgs,
    },
    /// Add migration flows from a CSV or Excel file: a list with columns for origin,
    /// destination and movers, or a square table with origins as rows. Shows what
    /// the file holds, and keeps nothing while something needs a decision.
    Flows {
        project: PathBuf,
        file: PathBuf,
        /// Sheet of an Excel workbook, if it has several.
        #[arg(long)]
        sheet: Option<String>,
        /// What to call these flows, such as the year.
        #[arg(long)]
        name: String,
        /// Column with the origin of each flow. Found by itself if left out.
        #[arg(long)]
        origin: Option<String>,
        /// Column with the destination.
        #[arg(long)]
        destination: Option<String>,
        /// Column with the number of movers.
        #[arg(long)]
        movers: Option<String>,
        /// Field of the map with the codes that the file uses, if not the area ids.
        #[arg(long, value_name = "FIELD")]
        codes: Option<String>,
        /// Turn origins into destinations and the other way round.
        #[arg(long)]
        swap: bool,
        /// Leave out flows from or to places that are not on the map.
        #[arg(long)]
        leave_out: bool,
        /// Add up rows with the same origin and destination.
        #[arg(long)]
        add_repeats: bool,
        /// Take flows below 0 as 0.
        #[arg(long)]
        zero_negatives: bool,
        /// Field with the people that rates of these flows are for.
        #[arg(long, value_name = "FIELD")]
        population: Option<String>,
        /// Replace flows that already have this name.
        #[arg(long)]
        replace: bool,
    },
    /// Internal migration indicators for the areas of the map, or for zones.
    Indicators {
        project: PathBuf,
        /// Name of the flows.
        #[arg(long)]
        flows: String,
        /// Field with the people of each area, for rates. Left out, it is the one
        /// given with the flows.
        #[arg(long, value_name = "FIELD")]
        population: Option<String>,
        /// For the zones of this run, and not for areas.
        #[arg(long, conflicts_with = "study")]
        run: Option<i64>,
        /// Which result of the run, from the best.
        #[arg(long, default_value_t = 1, requires = "run")]
        rank: i64,
        /// For the zones of this study.
        #[arg(long)]
        study: Option<i64>,
        /// Which zoning of the study, such as "lowest pearson".
        #[arg(long, default_value = "best", requires = "study")]
        kept: String,
        /// Fewest movers that count as a connection.
        #[arg(long, default_value_t = 1.0)]
        least: f64,
        /// Also save the indicators of the whole map to this .csv file.
        #[arg(long, short)]
        output: Option<PathBuf>,
        /// Also save those of each area or zone, as .csv, .gpkg, .shp or .parquet.
        #[arg(long, value_name = "FILE")]
        each: Option<PathBuf>,
        /// Save each with a row for every value, with names and units (.csv only).
        #[arg(long, requires = "each")]
        long: bool,
        /// Also save the flows between areas or zones, as a .csv table or as lines
        /// from origin to destination in a .geojson file.
        #[arg(long, value_name = "FILE")]
        flow_table: Option<PathBuf>,
        /// Save only this many flows, the largest.
        #[arg(long, requires = "flow_table")]
        largest: Option<usize>,
    },
    /// Fit a model of how movement falls with distance, which keeps the totals
    /// out of and into each area or zone (doubly constrained).
    Model {
        project: PathBuf,
        /// Name of the flows.
        #[arg(long)]
        flows: String,
        /// How movement falls: with a power of distance, or exponentially.
        #[arg(long, value_enum, default_value = "power")]
        decay: DecayKind,
        /// Model moves inside areas or zones too.
        #[arg(long)]
        inside: bool,
        /// Take the statistically most likely beta, not the one that gives the
        /// mean distance moved as in ASPIC. Only the power decay differs.
        #[arg(long)]
        most_likely: bool,
        /// For the zones of this run, and not for areas.
        #[arg(long, conflicts_with = "study")]
        run: Option<i64>,
        /// Which result of the run, from the best.
        #[arg(long, default_value_t = 1, requires = "run")]
        rank: i64,
        /// For the zones of this study.
        #[arg(long)]
        study: Option<i64>,
        /// Which zoning of the study, such as "lowest pearson".
        #[arg(long, default_value = "best", requires = "study")]
        kept: String,
        /// Also save the fit and the factors of each place to this .csv file.
        #[arg(long, short)]
        output: Option<PathBuf>,
        /// Also save every pair, with movers in the data and in the model, to this .csv file.
        #[arg(long, value_name = "FILE")]
        pairs: Option<PathBuf>,
    },
    /// See how migration indicators change with the number of zones, and between
    /// zonings with the same number, over many random zonings.
    Scales(ScalesArgs),
    /// Write one of the zonings of a comparison as CSV (AreaID,ZoneID).
    ScaleZoning {
        project: PathBuf,
        /// Number of the comparison.
        comparison: i64,
        /// Its number of zones.
        zones: usize,
        /// Which of the zonings, from 1. For runs this is the rank.
        zoning: usize,
        #[arg(long, short)]
        output: PathBuf,
    },
    /// Show the data, scenarios and runs in a project.
    Info { project: PathBuf },
    /// Save a scenario, run it and keep every zoning found.
    Run {
        project: PathBuf,
        /// Scenario name; an existing scenario gets the new settings.
        #[arg(long)]
        name: String,
        #[command(flatten)]
        contiguity: ContiguityArgs,
        #[command(flatten)]
        design: DesignArgs,
    },
    /// How certain borders are: the share of good zonings that separate each
    /// pair of neighbouring areas.
    Borders(BordersArgs),
    /// Study every possible zoning of a map with up to 64 areas: which is best,
    /// and how much statistics depend on where the borders run.
    Study {
        project: PathBuf,
        /// Scenario name; an existing scenario gets the new settings.
        #[arg(long)]
        name: String,
        #[command(flatten)]
        contiguity: ContiguityArgs,
        #[command(flatten)]
        design: DesignArgs,
        #[command(flatten)]
        question: QuestionArgs,
        /// Also study every number of zones from --zones up to this one, to see
        /// the effect of scale.
        #[arg(long, value_name = "ZONES")]
        up_to: Option<usize>,
        /// Also write the statistics of every zoning kept to this .csv file.
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Copy a project to pass on: in full, lite (without its source data), or both.
    Copy(CopyArgs),
    /// Write one zoning as CSV (AreaID,ZoneID).
    Export {
        project: PathBuf,
        #[arg(long)]
        run: i64,
        /// 1 is the best zoning of the run.
        #[arg(long, default_value_t = 1)]
        rank: i64,
        /// Save each zone as one merged shape, not the areas in it.
        #[arg(long)]
        merged: bool,
        /// File to write: .gpkg, .shp, .parquet or .csv.
        #[arg(long, short)]
        output: PathBuf,
    },
}

#[derive(Args)]
struct CopyArgs {
    project: PathBuf,
    /// New .gpkg file for a full copy, source data included.
    #[arg(long, required_unless_present = "lite")]
    full: Option<PathBuf>,
    /// New .gpkg file for a copy with the map, settings and results, but without
    /// the source data.
    #[arg(long)]
    lite: Option<PathBuf>,
    /// Keep every zoning in the lite copy, not only the best of each run and
    /// study. On small maps the source data can be worked out from many zonings.
    #[arg(long, requires = "lite")]
    every_zoning: bool,
    /// Give the zones of this run's best zoning their totals in the lite copy.
    #[arg(long, value_name = "RUN", requires = "lite")]
    totals: Option<i64>,
    /// Warn of totals above 0 and below this number.
    #[arg(long, default_value_t = 10.0, value_name = "NUMBER")]
    warn_below: f64,
}

#[derive(Args)]
struct BordersArgs {
    project: PathBuf,
    /// Judge by the zonings near those that this run found: an estimate.
    #[arg(long, required_unless_present = "study", conflicts_with = "study")]
    run: Option<i64>,
    /// Judge by all zonings, from a study that visited them.
    #[arg(long)]
    study: Option<i64>,
    /// Zonings count as good up to this many percent worse than the best, from 1 to 20.
    #[arg(long, default_value_t = 5, value_name = "PERCENT")]
    within: usize,
    /// With --run, look this many times longer, for less doubt.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u64).range(1..=1000))]
    effort: u64,
    /// Save a .csv table of pairs of areas, or lines for a map as .geojson.
    #[arg(long, short)]
    output: Option<PathBuf>,
}

#[derive(Args)]
struct QuestionArgs {
    /// Value to follow over all zonings: FIELD for the mean of the areas in a
    /// zone, or FIELD/BASE for a rate.
    #[arg(long, value_name = "FIELD[/BASE]")]
    x: Option<String>,
    /// Second value, compared with --x by correlation and predicted from it by
    /// regression.
    #[arg(long, value_name = "FIELD[/BASE]")]
    y: Option<String>,
    /// Field whose totals are checked for variation between zones, such as
    /// population. Correlation and slope are then also weighted by it.
    #[arg(long, value_name = "FIELD")]
    size: Option<String>,
}

impl QuestionArgs {
    fn question(&self) -> Question {
        let variable = |text: &String| {
            let (field, per) = text.split_once('/').map_or((text.as_str(), None), |(f, p)| (f, Some(p.to_owned())));
            Variable { field: field.into(), per }
        };
        Question { x: self.x.as_ref().map(variable), y: self.y.as_ref().map(variable), size: self.size.clone() }
    }
}

#[derive(Args)]
struct ReadArgs {
    /// Field that identifies each unit; rows are numbered from 1 without it.
    #[arg(long)]
    id: Option<String>,
    /// Text encoding of a shapefile that does not declare one, e.g. windows-1253.
    #[arg(long)]
    encoding: Option<String>,
    /// Coordinate system, e.g. EPSG:27700, if the file's own is missing or wrong.
    #[arg(long)]
    crs: Option<String>,
    /// Keep only units with these values of a field. E* keeps all that begin with E.
    #[arg(long, value_name = "FIELD=VALUE[,VALUE]")]
    only: Option<String>,
}

impl ReadArgs {
    fn options(&self) -> Result<ReadOptions> {
        Ok(ReadOptions {
            id_field: self.id.clone(),
            encoding: self.encoding.clone(),
            crs: self.crs.as_deref().map(Crs::parse).transpose()?,
            only: self.only.as_deref().map(|text| -> Result<Only> {
                let (field, values) = text.split_once('=').context("--only needs FIELD=VALUE")?;
                Ok(Only { field: field.trim().into(), values: values.split(',').map(str::to_owned).collect() })
            }).transpose()?,
        })
    }
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct FieldArgs {
    /// Comma-separated fields to copy into the project.
    #[arg(long, value_delimiter = ',')]
    fields: Vec<String>,
    /// Copy every field.
    #[arg(long)]
    all_fields: bool,
}

impl FieldArgs {
    fn choice(&self) -> Fields {
        if self.all_fields { Fields::All } else { Fields::Named(self.fields.clone()) }
    }
}

#[derive(Args)]
struct MapArgs {
    /// Polygon map (.shp, .geojson or .parquet).
    map: PathBuf,
    #[command(flatten)]
    read: ReadArgs,
    #[command(flatten)]
    contiguity: ContiguityArgs,
}

#[derive(Args)]
struct ContiguityArgs {
    #[arg(long, value_enum, default_value_t = RuleArg::Rook)]
    contiguity: RuleArg,
    /// Distance in map units under which positions count as equal.
    #[arg(long)]
    tolerance: Option<f64>,
    /// Join each island to its nearest neighbour.
    #[arg(long)]
    link_islands: bool,
    /// Make two areas neighbours, given by their ids. Can be repeated.
    #[arg(long, num_args = 2, value_names = ["AREA", "AREA"])]
    link: Vec<String>,
    /// Stop two areas from being neighbours. Can be repeated.
    #[arg(long, num_args = 2, value_names = ["AREA", "AREA"])]
    unlink: Vec<String>,
}

impl ContiguityArgs {
    fn spec(&self) -> ContiguitySpec {
        let rule = match self.contiguity {
            RuleArg::Rook => Rule::Rook,
            RuleArg::Queen => Rule::Queen,
        };
        let pairs = |ids: &[String]| ids.chunks_exact(2).map(|p| (p[0].clone(), p[1].clone())).collect();
        let edits = LinkEdits { linked: pairs(&self.link), unlinked: pairs(&self.unlink) };
        ContiguitySpec { rule, tolerance: self.tolerance, link_islands: self.link_islands, edits }
    }

    /// As [`Self::spec`], with the links edited in the project unless others are given.
    fn spec_in(&self, project: &Project) -> Result<ContiguitySpec> {
        let mut spec = self.spec();
        if spec.edits.is_empty() {
            spec.edits = project.link_edits()?;
            let (linked, unlinked) = (spec.edits.linked.len(), spec.edits.unlinked.len());
            if linked + unlinked > 0 {
                println!("Using the project's own links: {linked} added, {unlinked} removed");
            }
        }
        Ok(spec)
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum RuleArg {
    /// Units share a stretch of border.
    Rook,
    /// Units share at least a corner.
    Queen,
}

#[derive(Clone, Copy, ValueEnum)]
enum MeasureArg {
    /// The stricter: suggests fewer zones.
    Bic,
    /// Allows more zones.
    Aic,
}

#[derive(Args)]
struct DesignArgs {
    /// Number of zones to build.
    #[arg(long, short, required_unless_present = "auto", conflicts_with = "auto")]
    zones: Option<usize>,
    /// Try a range of zone numbers and use the best one.
    #[arg(long)]
    auto: bool,
    /// Fewest zones to try with --auto.
    #[arg(long, default_value_t = 1)]
    from: usize,
    /// Most zones to try with --auto; if left out, a quarter of the areas up to 100, or up to a fiftieth of them on maps over 5,000. Less if --min-areas leaves no room.
    #[arg(long)]
    to: Option<usize>,
    /// How --auto weighs a good fit against many zones.
    #[arg(long, value_enum, default_value_t = MeasureArg::Bic)]
    measure: MeasureArg,
    /// Shuffled maps that --auto compares with, to discount luck.
    #[arg(long, default_value_t = 19)]
    shuffles: usize,
    /// Equal totals of a field in every zone: FIELD or FIELD=WEIGHT.
    /// This and the next three options can be repeated and mixed. Weights are
    /// relative, and 1 if left out.
    #[arg(long, value_name = "FIELD[=WEIGHT]")]
    equal: Vec<String>,
    /// Similar values within zones: FIELD, or FIELD/BASE to divide by another field.
    #[arg(long, value_name = "FIELD[/BASE][=WEIGHT]")]
    similar: Vec<String>,
    /// The same on a logarithmic scale, for fields with a few very large values.
    #[arg(long, value_name = "FIELD[/BASE][=WEIGHT]")]
    similar_log: Vec<String>,
    /// Similar rates within zones, allowing for chance in counts of cases.
    #[arg(long, value_name = "CASES/POPULATION[=WEIGHT]")]
    rate: Vec<String>,
    /// Measure --equal by absolute gaps, not squared ones.
    #[arg(long)]
    absolute: bool,
    /// Zones that keep moves inside them, for flows in a project: the NAME of the flows.
    #[arg(long, value_name = "NAME[=WEIGHT]")]
    keep_moves: Vec<String>,
    /// Judge --keep-moves by the share of moves kept alone, not by how far it exceeds
    /// what zones of their size would keep by chance. One zone then tends to take nearly everything.
    #[arg(long)]
    plain_share: bool,
    /// Judge --rate by chi-square, not Poisson deviance.
    #[arg(long)]
    chi_square: bool,
    /// Weight on compact shapes relative to all the criteria together (1 = equal weight).
    #[arg(long, default_value_t = 0.0)]
    compactness: f64,
    /// Independent random starts.
    #[arg(long, default_value_t = 20)]
    runs: usize,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    #[arg(long, default_value_t = 1000)]
    max_sweeps: usize,
    /// Search on the graphics card. Needs exactly one --similar, --similar-log or --rate. --auto still finds the number of zones on the CPU.
    #[arg(long)]
    gpu: bool,
    /// Skip simulated annealing, which improves the best starts further: faster, but zones fit less well.
    #[arg(long)]
    no_annealing: bool,
    /// Skip solving small groups of neighbouring zones exactly, which improves the best starts further.
    #[arg(long)]
    no_exact_groups: bool,
    /// Fewest areas in a zone; 1 sets no limit.
    #[arg(long, default_value_t = 3)]
    min_areas: usize,
}

impl DesignArgs {
    fn spec(&self, contiguity: ContiguitySpec) -> Result<Spec> {
        let mut criteria = Vec::new();
        for text in &self.equal {
            let (field, weight) = weighted(text)?;
            criteria.push(Criterion { aim: Aim::EqualTotals { field: field.into(), squared: !self.absolute }, weight });
        }
        for (texts, log) in [(&self.similar, false), (&self.similar_log, true)] {
            for text in texts {
                let (value, weight) = weighted(text)?;
                let (field, per) = value.split_once('/').map_or((value, None), |(f, p)| (f, Some(p.to_owned())));
                criteria.push(Criterion { aim: Aim::SimilarValues { field: field.into(), per, log }, weight });
            }
        }
        for text in &self.rate {
            let (value, weight) = weighted(text)?;
            let (cases, population) = value.split_once('/').context("--rate needs CASES/POPULATION")?;
            let (cases, population) = (cases.into(), population.into());
            criteria.push(Criterion { aim: Aim::SimilarRates { cases, population, chi_square: self.chi_square }, weight });
        }
        for text in &self.keep_moves {
            let (flows, weight) = weighted(text)?;
            criteria.push(Criterion { aim: Aim::MovesInside { flows: flows.into(), beyond_chance: !self.plain_share }, weight });
        }
        ensure!(!criteria.is_empty(), "choose at least one of --equal, --similar, --similar-log, --rate and --keep-moves");
        Ok(Spec {
            criteria,
            zones: self.zones.unwrap_or(self.from),
            compactness: self.compactness,
            runs: self.runs,
            seed: self.seed,
            max_sweeps: self.max_sweeps,
            contiguity,
            graphics_card: if self.gpu { Some(graphics_card().context("this computer has no suitable graphics card")?) } else { None },
            annealing: !self.no_annealing,
            exact_groups: !self.no_exact_groups,
            fewest: self.min_areas.max(1),
            balance: true,
        })
    }
}

impl DesignArgs {
    fn range(&self, areas: usize) -> Range {
        let measure = match self.measure {
            MeasureArg::Bic => Measure::Bic,
            MeasureArg::Aic => Measure::Aic,
        };
        Range { lowest: self.from, highest: self.to.unwrap_or((areas / 4).clamp(2, (areas / 50).max(100)).min(areas / (2 * self.min_areas.max(1))).max(2)), measure, shuffles: self.shuffles }
    }
}

/// Prints the curve and returns the suggested number of zones.
fn pick(curve: &Curve, range: &Range) -> Result<usize> {
    let points = &curve.points;
    println!("{:>7} {:>16} {:>12} {:>12}", "Zones", "Score", "BIC", "AIC");
    for p in points {
        let e = p.evidence.map_or([const { String::new() }; 2], |e| [e.bic, e.aic].map(|v| format!("{v:.1}")));
        println!("{:>7} {:>16.6} {:>12} {:>12}", p.zones, p.score, e[0], e[1]);
    }
    let best = suggest(points, range.measure)
        .context("BIC and AIC need a single --similar, --similar-log or --rate; choose from the scores above and give --zones")?;
    let (from, to, best) = (best.from, best.to, best.zones);
    println!("Suggested number of zones: {best}");
    if from < to {
        println!("About as good: {from} to {to}");
    }
    if best == 1 {
        println!("Warning: no zoning beats chance, so the values show no regional pattern");
    } else if best == range.lowest || best == range.highest {
        println!("Warning: this is the end of the range tried, so the best number may lie beyond it");
    }
    if let Some(lucky) = curve.lucky {
        println!("Shuffled maps that look as patterned: {lucky} of {}", range.shuffles);
    }
    Ok(best)
}

/// Splits FIELD=WEIGHT.
fn weighted(text: &str) -> Result<(&str, f64)> {
    let Some((name, weight)) = text.rsplit_once('=') else { return Ok((text, 1.0)) };
    Ok((name, weight.parse().with_context(|| format!("{weight} is not a weight"))?))
}

/// Everything needed to repeat a run and check it used the same data.
#[derive(Serialize)]
struct Report<'a> {
    program: &'static str,
    version: &'static str,
    map: &'a Path,
    data_sha256: String,
    settings: &'a Spec,
    island_links: Vec<[&'a str; 2]>,
    runs_best_first: Vec<RunReport>,
}

#[derive(Serialize)]
struct RunReport {
    run: usize,
    /// Equal for runs that found the very same zones.
    zoning_code: String,
    score: f64,
    /// Own score of each criterion, and its share of the random average.
    criterion_scores: Vec<f64>,
    relative_to_random: Vec<f64>,
    border_length: f64,
    combined: f64,
    moves: usize,
    converged: bool,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Info(map) => info(&map),
        Command::Contiguity { map, output } => {
            let (layer, graph, _) = load(&map)?;
            let mut csv = String::from("AreaID,NeighbourID,BorderLength\n");
            for a in 0..graph.len() as u32 {
                for (b, border) in graph.borders(a) {
                    csv += &format!("{},{},{border}\n", quote(&layer.ids[a as usize]), quote(&layer.ids[b as usize]));
                }
            }
            write(&output, &csv)
        }
        Command::Zone { map, design, output } => zone(&map, &design, &output),
        Command::Mcp { folder } => {
            let folder = folder.or_else(zds_agent::Workshop::usual_folder).context("no folder for documents was found; give --folder")?;
            zds_agent::mcp::serve(folder).map_err(|e| anyhow::anyhow!("{e}"))
        }
        Command::Project(command) => project(command),
    }
}

fn load(args: &MapArgs) -> Result<(Layer, Graph, Links)> {
    let layer = Layer::read(&args.map, &args.read.options()?).with_context(|| format!("reading {}", args.map.display()))?;
    let (graph, links) = args.contiguity.spec().build(&layer)?;
    Ok((layer, graph, links))
}

fn info(args: &MapArgs) -> Result<()> {
    let (layer, graph, links) = load(args)?;
    let pieces = graph.components();
    println!("Units:          {}", layer.len());
    println!("Coordinates:    {}", system(layer.crs.as_ref()));
    println!("Fields:         {}", layer.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "));
    println!("Contiguities:   {}", graph.edge_count());
    println!("Links added:    {}", links.len());
    println!("Pieces:         {} (largest has {} units)", pieces.len(), pieces[0].len());
    println!("Isolated units: {}", pieces.iter().filter(|p| p.len() == 1).count());
    Ok(())
}

fn system(crs: Option<&Crs>) -> String {
    crs.map_or_else(|| "unknown (set it with --crs)".into(), Crs::label)
}

fn zone(map: &MapArgs, args: &DesignArgs, output: &Path) -> Result<()> {
    let report_path = output.with_extension("json");
    ensure!(report_path != output, "the output should be a .csv file; run details are written as .json");
    ensure!(args.keep_moves.is_empty(), "--keep-moves needs a project with flows; see zds project run");
    let mut spec = args.spec(map.contiguity.spec())?;
    let (layer, graph, links) = load(map)?;
    if args.auto {
        let range = args.range(layer.len());
        spec.zones = pick(&explore(&layer, &graph, &spec, &range, &Control::default())?, &range)?;
    }
    let objective = spec.objective(&layer)?;
    let clock = Instant::now();
    let outcomes = design(&graph, &objective, &spec.settings())?;
    let elapsed = clock.elapsed();
    let best = &outcomes[0];
    best.partition.check(&graph).context("internal error: the best zoning is not valid")?;

    let codes = Codes::new(&layer.ids);
    let codes: Vec<u128> = outcomes.iter().map(|o| codes.zoning(o.partition.zone_of(), spec.zones)).collect();
    let variety = Variety {
        different: codes.iter().collect::<HashSet<_>>().len(),
        best: codes.iter().filter(|&&c| c == codes[0]).count(),
    };

    write(output, &zones_csv(layer.ids.iter().map(String::as_str).zip(best.partition.zone_of().iter().map(|z| z + 1))))?;
    let report = Report {
        program: "zds",
        version: env!("CARGO_PKG_VERSION"),
        map: &map.map,
        data_sha256: fingerprint(&map.map)?,
        settings: &spec,
        island_links: links.iter().map(|&(a, b)| [a, b].map(|u| layer.ids[u as usize].as_str())).collect(),
        runs_best_first: outcomes
            .iter()
            .zip(&codes)
            .map(|(o, code)| RunReport {
                zoning_code: format!("{code:032x}"),
                run: o.run,
                score: o.score,
                criterion_scores: o.scores.clone(),
                relative_to_random: o.relative.clone(),
                border_length: o.cut,
                combined: o.combined,
                moves: o.moves,
                converged: o.converged,
            })
            .collect(),
    };
    write(&report_path, &serde_json::to_string_pretty(&report)?)?;

    println!("{} units into {} zones, {} runs in {elapsed:.2?}", graph.len(), spec.zones, spec.runs);
    if spec.criteria.len() > 1 {
        for (c, relative) in spec.criteria.iter().zip(&best.relative) {
            println!("  {}: {:.0}% of the random average", c.aim, 100.0 * relative);
        }
    }
    let worst = outcomes.iter().map(|o| o.score).fold(f64::MIN, f64::max);
    summary(best.score, worst, outcomes.iter().filter(|o| !o.converged).count());
    agreement(variety, spec.runs);
    println!("Wrote {} and {}", output.display(), report_path.display());
    Ok(())
}

fn summary(best: f64, worst: f64, unconverged: usize) {
    println!("Best score {best:.6}; worst {worst:.6}");
    if unconverged > 0 {
        println!("Warning: {unconverged} runs stopped at --max-sweeps before settling");
    }
}

fn agreement(variety: Variety, starts: usize) {
    if starts > 1 {
        println!("Different zonings: {}; starts that found the best: {} of {starts}", variety.different, variety.best);
    }
}

fn project(command: ProjectCommand) -> Result<()> {
    match command {
        ProjectCommand::New { project, map, read, fields } => {
            let created = Project::create(&project, &map, &read.options()?, &fields.choice())
                .with_context(|| format!("creating {}", project.display()))?;
            println!("Created {} with {} areas", project.display(), created.layer()?.len());
            println!("Coordinates: {}", system(created.crs()?.as_ref()));
        }
        ProjectCommand::Join { project, file, sheet, key, encoding, fields } => {
            let joined = open(&project)?.add_sheet(&file, sheet.as_deref(), key.as_deref(), encoding.as_deref(), &fields.choice())?;
            println!("Joined {}", file.display());
            println!("Areas with no row in the file: {}", joined.unmatched_units);
            println!("Rows matching no area:         {}", joined.unmatched_rows);
        }
        ProjectCommand::Flows { project, file, sheet, name, origin, destination, movers, codes, swap, leave_out, add_repeats, zero_negatives, population, replace } => {
            let options = FlowOptions { sheet, origin, destination, movers, code_field: codes, swap, leave_out, add_repeats, zero_negatives, population };
            let mut project = open(&project)?;
            let (_, report) = read_flows(&file, &project.layer()?, &options)?;
            flow_report(&report);
            let problems = report.problems(&options);
            ensure!(problems.is_empty(), "nothing was kept:\n  {}\nSee --leave-out, --add-repeats and --zero-negatives", problems.join("\n  "));
            project.add_flows(&name, &file, &options, replace)?;
            println!("Kept as {name}");
        }
        ProjectCommand::Indicators { project, flows, population, run, rank, study, kept, least, output, each, long, flow_table, largest } => {
            let project = open(&project)?;
            let places = places(run, rank, study, kept);
            let population = population.or(project.flow_set(&flows)?.options.population);
            let found = project.migration(&Wanted { flows, population, least, places })?;
            for i in &found.system {
                println!("{:<42}{:>16}  {}", i.name, i.value.map_or("no data".into(), shown), if i.value.is_some() { i.unit } else { "" });
            }
            match &found.wanted.population {
                Some(field) => println!("\nRates are for the people in {field}."),
                None => println!("\nThere are no rates without --population."),
            }
            if found.inside_areas < found.zone_of.len() {
                println!("The file gives moves inside {} of {} areas. Those inside the others are not counted.", found.inside_areas, found.zone_of.len());
            }
            output.iter().try_for_each(|path| project.export_system(&found, path))?;
            each.iter().try_for_each(|path| project.export_places(&found, long, path))?;
            flow_table.iter().try_for_each(|path| project.export_flows(&found, largest, None, path))?;
            for path in output.iter().chain(&each).chain(&flow_table) {
                println!("Saved {}", path.display());
            }
        }
        ProjectCommand::Model { project, flows, decay, inside, most_likely, run, rank, study, kept, output, pairs } => {
            let project = open(&project)?;
            let found = project.migration(&Wanted { flows, population: None, least: 1.0, places: places(run, rank, study, kept) })?;
            let model = project.interaction(&found, ModelSpec { decay: decay.into(), inside, likely: most_likely }, &Control::default())?;
            println!("Distance decay (beta):    {:.6}", model.beta);
            println!("R squared:                {:.5}", model.r_squared);
            println!("Index of dissimilarity:   {:.3}% of movers", model.dissimilarity);
            println!("Mean distance moved:      {:.3} {}", model.observed_distance, model.distance_unit);
            println!("Mean distance in model:   {:.3} {}", model.predicted_distance, model.distance_unit);
            println!("Movers modelled:          {:.0}", model.movers);
            if inside && found.inside_areas < found.zone_of.len() {
                println!("The file gives moves inside {} of {} areas. Those inside the others are missing from the model.", found.inside_areas, found.zone_of.len());
            }
            output.iter().try_for_each(|path| project.export_model(&found, &model, path))?;
            pairs.iter().try_for_each(|path| project.export_predicted(&found, &model, path))?;
            for path in output.iter().chain(&pairs) {
                println!("Saved {}", path.display());
            }
        }
        ProjectCommand::Scales(a) => {
            let mut project = open(&a.project)?;
            let compared = if a.runs.is_empty() {
                let to = match a.to {
                    Some(to) => to,
                    None => project.layer()?.len(),
                };
                Compared::Random { contiguity: a.contiguity.spec_in(&project)?, from: a.from, to, step: a.step, each: a.zonings, seed: a.seed }
            } else {
                Compared::Runs { runs: a.runs }
            };
            let population = a.population.or(project.flow_set(&a.flows)?.options.population);
            let model = a.model.map(|decay| ModelSpec { decay: decay.into(), inside: a.inside, likely: a.most_likely });
            let id = project.compare_scales(&ScaleSpec { flows: a.flows, population, least: a.least, model, compared }, &Control::default())?;
            show_comparison(&project.scales()?.into_iter().find(|s| s.id == id).context("the comparison was not stored")?);
            a.output.iter().try_for_each(|path| project.export_scale(id, false, path))?;
            a.values.iter().try_for_each(|path| project.export_scale(id, true, path))?;
            for path in a.output.iter().chain(&a.values) {
                println!("Saved {}", path.display());
            }
        }
        ProjectCommand::ScaleZoning { project, comparison, zones, zoning, output } => {
            open(&project)?.export_scale_zoning(comparison, zones, zoning, &output)?;
            println!("Saved {}", output.display());
        }
        ProjectCommand::Info { project } => project_info(&open(&project)?)?,
        ProjectCommand::Run { project, name, contiguity, design } => {
            let mut project = open(&project)?;
            let mut spec = design.spec(contiguity.spec_in(&project)?)?;
            project.save_scenario(&name, &spec)?;
            if design.auto {
                let range = design.range(project.layer()?.len());
                let id = project.explore(&name, &range, &Control::default())?;
                let found = project.explorations()?.into_iter().find(|e| e.id == id).context("the range was not stored")?;
                spec.zones = pick(&found.curve, &range)?;
                project.save_scenario(&name, &spec)?;
            }
            let id = project.run(&name)?;
            let run = project.runs()?.into_iter().find(|r| r.id == id).context("the run was not stored")?;
            println!("Run {id}: {} zones, {} zonings in {:.3} s", spec.zones, run.solutions, run.seconds);
            summary(run.best_score, run.worst_score, run.unconverged);
            if let Some(variety) = run.variety {
                agreement(variety, run.solutions);
            }
            if spec.criteria.iter().any(|c| c.aim.flows().is_some()) {
                let zone_of: Vec<u32> = project.zoning(id, 1)?.iter().map(|z| z.1 - 1).collect();
                for (name, flows) in project.flows_for(&spec)? {
                    let (inside, expected) = Kept::new(&flows, &zone_of, spec.zones).shares();
                    println!("Moves of {name} kept inside: {:.1}%, where chance would give {:.1}%", 100.0 * inside, 100.0 * expected);
                }
            }
        }
        ProjectCommand::Copy(a) => {
            let project = open(&a.project)?;
            // Both names are checked before anything is written.
            for path in a.full.iter().chain(&a.lite) {
                project.check_copy(path)?;
            }
            if let Some(path) = &a.full {
                project.copy_full(path)?;
                println!("Wrote {}, with all source data", path.display());
            }
            if let Some(path) = &a.lite {
                if let Some(run) = a.totals {
                    let single = project.single_areas(run, 1)?;
                    if single > 0 {
                        eprintln!("Warning: {single} zones have only one area, so their totals are source data");
                    }
                    for small in project.small_totals(run, 1, a.warn_below)? {
                        eprintln!("Warning: {} zones have a total of {} below {}, which could point to single people", small.zones, small.field, a.warn_below);
                    }
                }
                project.copy_lite(path, &Lite { every_zoning: a.every_zoning, totals: a.totals.map(|run| (run, 1)) })?;
                println!("Wrote {}, without source data", path.display());
                if a.every_zoning {
                    eprintln!("Warning: on a small map, values of areas can be worked out from the scores of many zonings");
                }
            }
        }
        ProjectCommand::Borders(a) => {
            let mut project = open(&a.project)?;
            let found = match (a.run, a.study) {
                (Some(run), _) => project.run_borders(run, a.within, a.effort, &Control::default())?,
                (_, study) => project
                    .study_borders(study.context("give --run or --study")?, a.within)?
                    .context("that study has no borders: it does not exist, did not visit all zonings, or was made by an earlier version")?,
            };
            match (found.zonings, found.doubt) {
                (Some(n), _) => println!("Good zonings, at most {}% worse than the best: {n}", a.within),
                (_, doubt) => println!(
                    "Estimated from walks among zonings at most {}% worse than the best, from {} starts; typical doubt {:.1} percentage points",
                    a.within, found.starts.unwrap_or(0), 100.0 * doubt.unwrap_or(0.0)
                ),
            }
            let count = |from: f64, to: f64| found.borders.iter().filter(|b| b.share >= from && b.share < to).count();
            println!("Borders in at least 90% of them: {}; in 50 to 90%: {}; in fewer: {}", count(0.9, 2.0), count(0.5, 0.9), count(0.0, 0.5));
            if let Some(output) = a.output {
                project.export_borders(&found, &output)?;
                println!("Wrote {}", output.display());
            }
        }
        ProjectCommand::Study { project, name, contiguity, design, question, up_to, output } => {
            ensure!(!design.auto, "a study needs --zones; --auto cannot be used here");
            let mut project = open(&project)?;
            let spec = design.spec(contiguity.spec_in(&project)?)?;
            project.save_scenario(&name, &spec)?;
            let ids = project.study_scales(&name, up_to, &question.question(), &Control::default())?;
            let studies: Vec<_> = project.studies()?.into_iter().filter(|s| ids.contains(&s.id)).collect();
            for study in &studies {
                show_study(study);
                println!();
            }
            if studies.len() > 1 {
                show_scales(&studies);
            }
            if let Some(output) = output {
                project.export_study(ids[0], &output)?;
                println!("Wrote {}", output.display());
            }
        }
        ProjectCommand::Export { project, run, rank, merged, output } => {
            let content = if merged { Content::Zones } else { Content::Areas };
            open(&project)?.export(run, rank, content, &output)?;
            println!("Wrote {}", output.display());
        }
    }
    Ok(())
}

/// How correlations change with the number of zones.
fn show_scales(studies: &[StudySummary]) {
    for name in ["pearson", "pearson_weighted"] {
        let spreads: Vec<_> = studies.iter().filter_map(|s| Some((s, s.findings.spreads.iter().find(|p| p.statistic == name)?))).collect();
        let Some((_, first)) = spreads.first() else { continue };
        println!("{name} by number of zones{}", first.areas.map_or(String::new(), |v| format!(" (areas themselves: {v:.4})")));
        println!("{:>5} {:>12} {:>12} {:>12}", "Zones", "5%", "Median", "95%");
        for (study, spread) in &spreads {
            let [low, _, median, _, high] = spread.percentiles;
            println!("{:>5} {low:>12.4} {median:>12.4} {high:>12.4}", study.spec.zones);
        }
        println!();
    }
}

fn show_study(study: &StudySummary) {
    let f = &study.findings;
    println!("Study {}: {} zones, {:.1} s", study.id, study.spec.zones, study.seconds);
    match &f.count {
        Some(count) => println!("Possible zonings: {count}"),
        None => println!("Possible zonings: too many to count on this map"),
    }
    match (f.complete, f.studied) {
        (true, _) => println!("All of them were visited, so the best is proven"),
        (false, 0) => {}
        (false, n) => println!("Statistics come from a fair random sample of {n}"),
    }
    if !f.complete {
        println!("The best zoning is {}", if f.proven { "proven" } else { "the best found, and not proven" });
    }
    if f.search <= f.best * (1.0 + 1e-9) {
        println!("The usual search found {}", if f.proven { "the best one too" } else { "it" });
    } else {
        let gap = 100.0 * (f.search / f.best - 1.0);
        println!("The usual search found one {gap:.2}% worse; {} of those studied are better than that", f.better_than_search);
    }
    if !f.spreads.is_empty() {
        println!("{:<16} {:>12} {:>12} {:>12} {:>12} {:>12} {:>12}", "Statistic", "Least", "5%", "Median", "95%", "Most", "Areas");
    }
    for s in &f.spreads {
        let areas = s.areas.map_or(String::new(), |v| format!("{v:.4}"));
        let [low, _, median, _, high] = s.percentiles;
        println!("{:<16} {:>12.4} {low:>12.4} {median:>12.4} {high:>12.4} {:>12.4} {areas:>12}", s.statistic, s.least, s.most);
    }
}

fn open(path: &Path) -> Result<Project> {
    Project::open(path).with_context(|| format!("opening {}", path.display()))
}

fn project_info(project: &Project) -> Result<()> {
    println!("Areas:       {}", project.layer()?.len());
    println!("Coordinates: {}", system(project.crs()?.as_ref()));
    if let Some(only) = project.map_only()? {
        println!("Part of map: where {only}");
    }
    println!("\nData");
    for source in project.sources()? {
        let state = match source.state {
            SourceState::Unchanged => "original unchanged",
            SourceState::Changed => "original has changed since import",
            SourceState::Missing => "original not found",
        };
        println!("  {} {} ({state})", source.kind, source.path.display());
        println!("      {}", source.fields.join(", "));
    }
    let flows = project.flow_sets()?;
    if !flows.is_empty() {
        println!("\nFlows");
    }
    for set in flows {
        println!("  {}: {:.0} movers between areas, {:.0} inside {} areas; from {}", set.name, set.report.between, set.report.inside, set.report.inside_areas, set.path);
    }
    println!("\nScenarios");
    for (name, spec) in project.scenarios()? {
        let total: f64 = spec.criteria.iter().map(|c| c.weight).sum();
        let list: Vec<_> = spec.criteria.iter().map(|c| format!("{} {:.0}%", c.aim, 100.0 * c.weight / total)).collect();
        println!("  {name}: {} zones; {}", spec.zones, list.join(", "));
    }
    println!("\nRuns");
    for r in project.runs()? {
        println!("  {}  {}  {}: {} zones, {} zonings, best score {:.6}", r.id, r.created_at, r.scenario, r.spec.zones, r.solutions, r.best_score);
    }
    Ok(())
}

impl From<DecayKind> for Decay {
    fn from(kind: DecayKind) -> Self {
        match kind {
            DecayKind::Power => Decay::Power,
            DecayKind::Exponential => Decay::Exponential,
        }
    }
}

/// The indicators that matter most for scale, at up to ten numbers of zones.
fn show_comparison(found: &Scales) {
    println!("Comparison {}, {:.1} s", found.id, found.seconds);
    println!("Mean of the zonings, and in brackets the lowest and highest");
    for key in ["G_CMI", "G_MEI", "G_NMR", "G_MeanMDBetween", "Beta"] {
        let Some(i) = found.indicators.iter().find(|i| i.key == key && i.spreads.iter().any(|s| s.defined > 0)) else { continue };
        println!("\n{}{}", i.name, if i.unit.is_empty() { String::new() } else { format!(", {}", i.unit) });
        for s in i.spreads.iter().step_by(i.spreads.len().div_ceil(10)) {
            if let (Some(mean), Some(least), Some(most)) = (s.mean, s.least, s.most) {
                let missing = if s.defined < s.zonings { format!("  {} zonings without a value", s.zonings - s.defined) } else { String::new() };
                println!("{:>8} zones {mean:>12.4}  ({least:.4} to {most:.4}){missing}", s.zones);
            }
        }
        if let Some(areas) = i.areas {
            println!("{:>8} {areas:>18.4}", "areas");
        }
        if let Some(t) = &i.trend {
            println!("   Slope against log10 of the number of zones, from {} zones: {:.4} (R squared {:.4})", t.from, t.slope, t.r_squared);
        }
    }
    if matches!(found.spec.compared, Compared::Random { .. }) {
        println!("\n{}", if found.fair { "Every possible zoning was as likely as any other." } else { "Random zonings were grown from random areas, so some are more likely than others." });
    }
}

fn places(run: Option<i64>, rank: i64, study: Option<i64>, kept: String) -> Places {
    match (run, study) {
        (Some(run), _) => Places::Run { run, rank },
        (_, Some(study)) => Places::Study { study, kept },
        _ => Places::Areas,
    }
}

/// Large numbers in full, small ones with three digits that count.
fn shown(v: f64) -> String {
    if v == v.round() { format!("{v}") } else if v.abs() >= 1000.0 { format!("{v:.0}") } else if v.abs() >= 1.0 { format!("{v:.3}") } else { format!("{v:.5}") }
}

fn flow_report(r: &FlowReport) {
    match &r.columns {
        Some([o, d, m]) => println!("A list: origin from {o}, destination from {d}, movers from {m}"),
        None => println!("A square table, with origins as rows"),
    }
    if let Some(corner) = &r.corner {
        println!("Its corner says: {corner}. If origins are the columns, use --swap");
    }
    println!("For example:");
    for (a, b, movers) in &r.largest {
        println!("  {movers} moved from {a} to {b}");
    }
    println!("Counted in the file:          {:.0}", r.total);
    println!("  between areas:              {:.0}", r.between);
    println!("  inside areas:               {:.0} (in {} areas)", r.inside, r.inside_areas);
    println!("  origin not on the map:      {:.0}", r.arriving);
    println!("  destination not on the map: {:.0}", r.leaving);
    println!("  neither on the map:         {:.0}", r.total - r.between - r.inside - r.arriving - r.leaving);
    println!("Pairs with movers both ways: {}; one way only: {}", r.both_ways, r.one_way);
    println!("Areas without any flow:      {}", r.unused_areas);
    for (count, what) in [
        (r.repeats, "rows that repeat an earlier pair"), (r.negatives, "flows below 0"),
        (r.blanks, "empty cells, taken as 0"), (r.thousands, "numbers with commas between thousands"),
    ] {
        if count > 0 {
            println!("Note: {count} {what}");
        }
    }
    if !r.outside.is_empty() {
        println!("Not on the map: {} codes. The largest:", r.outside.len());
        for o in r.outside.iter().take(8) {
            let side = if o.is_origin { "origin" } else { "destination" };
            println!("  {side} {} {}: {:.0}", o.code, o.label.as_deref().unwrap_or_default(), o.movers);
        }
    }
}

fn zones_csv<'a>(zones: impl Iterator<Item = (&'a str, u32)>) -> String {
    zones.fold(String::from("AreaID,ZoneID\n"), |csv, (id, z)| csv + &format!("{},{z}\n", quote(id)))
}

fn write(path: &Path, text: &str) -> Result<()> {
    fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

fn quote(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_owned() }
}
