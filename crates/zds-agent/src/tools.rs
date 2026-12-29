//! The list of tools, with what a model is told about each.

use crate::{Answer, Workshop, design, files, guide, input, migration, projects};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use zds_core::Control;

type Run = Box<dyn Fn(&Workshop, Value, &Control) -> Answer + Send + Sync>;

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// Whether it changes nothing on the computer.
    pub only_reads: bool,
    /// JSON Schema of the arguments.
    pub schema: Map<String, Value>,
    run: Run,
}

impl Tool {
    /// Lets a model leave these out.
    #[cfg(feature = "chat")]
    pub(crate) fn optional(&mut self, names: &[&str]) {
        if let Some(Value::Array(required)) = self.schema.get_mut("required") {
            required.retain(|r| !names.iter().any(|n| r == n));
        }
    }

    pub(crate) fn run(&self, workshop: &Workshop, arguments: Map<String, Value>, control: &Control) -> Answer {
        (self.run)(workshop, without_nulls(Value::Object(arguments)), control)
    }
}

/// Models often write `null` for what they leave out.
fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(map.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, without_nulls(v))).collect()),
        Value::Array(list) => Value::Array(list.into_iter().map(without_nulls).collect()),
        other => other,
    }
}

pub(crate) fn tool<A: DeserializeOwned + JsonSchema + 'static>(
    name: &'static str, title: &'static str, only_reads: bool, description: &'static str,
    run: fn(&Workshop, A, &Control) -> Answer,
) -> Tool {
    let schema = schema::<A>();
    let known: Vec<String> = schema.get("properties").and_then(Value::as_object).map_or(vec![], |p| p.keys().cloned().collect());
    let run = move |workshop: &Workshop, arguments: Value, control: &Control| {
        // A misspelt setting must not be passed over in silence.
        if let Some(other) = arguments.as_object().and_then(|a| a.keys().find(|k| !known.contains(k))) {
            return input(format!("{name} has no argument {other}; it has {}", known.join(", ")));
        }
        match serde_json::from_value(arguments) {
            Ok(arguments) => run(workshop, arguments, control),
            Err(e) => input(format!("these arguments do not fit {name}: {e}")),
        }
    };
    Tool { name, title, description, only_reads, schema, run: Box::new(run) }
}

/// A plain schema: everything in one place, and no "or null", since some
/// programs and small models cannot follow more.
fn schema<A: JsonSchema>() -> Map<String, Value> {
    let settings = SchemaSettings::draft2020_12().with(|s| s.inline_subschemas = true);
    let mut schema = settings.into_generator().into_root_schema_for::<A>().to_value();
    simplify(&mut schema);
    let Value::Object(schema) = schema else { unreachable!("arguments are objects") };
    schema
}

fn simplify(value: &mut Value) {
    match value {
        Value::Object(map) => {
            // Properties can have any name, also one of those removed here.
            if map.get("type").is_some_and(|t| t.is_string() || t.is_array()) || map.contains_key("$schema") {
                ["$schema", "title", "format"].iter().for_each(|key| drop(map.remove(*key)));
                map.retain(|key, v| key != "default" || !v.is_null());
            }
            if let Some(Value::Array(kinds)) = map.get_mut("type") {
                kinds.retain(|k| k != "null");
                if let [only] = &kinds[..] {
                    let only = only.clone();
                    map.insert("type".into(), only);
                }
            }
            if let Some(Value::Array(values)) = map.get_mut("enum") {
                values.retain(|v| !v.is_null());
            }
            if let Some(Value::Array(options)) = map.get_mut("anyOf") {
                options.retain(|o| o["type"] != "null");
                if options.len() == 1
                    && let Value::Object(only) = options.remove(0)
                {
                    map.remove("anyOf");
                    // What was said about the argument counts more than about its type.
                    for (k, v) in only {
                        map.entry(k).or_insert(v);
                    }
                }
            }
            map.values_mut().for_each(simplify);
        }
        Value::Array(list) => list.iter_mut().for_each(simplify),
        _ => {}
    }
}

/// Handled by [`Workshop::start`]; here only for its schema.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "read as JSON")]
struct CheckJob {
    /// Number of the job, as given by the tool that answered "running".
    job: u64,
    /// Stop the job. Nothing of it is kept.
    #[serde(default)]
    cancel: bool,
}

pub fn tools() -> Vec<Tool> {
    vec![
        tool("read_guide", "Read the guide", true, guide::ABOUT, guide::read_guide),
        tool("describe_file", "Look at a data file", true,
            "Shows what a file on this computer holds: areas, coordinate system and fields of a map (.shp, .geojson, .parquet), or columns and first rows of a table (.csv, .xlsx, .xls, .ods). If a workbook has several sheets it lists them; call it again with one.",
            files::describe_file),
        tool("check_match", "Compare codes of areas", true,
            "Compares the codes of areas in two files, such as a map and a table, and shows which are missing. Use it before making a project. Codes that do not match usually mean files of different years.",
            files::check_match),
        tool("create_project", "Make a project", false,
            "Makes a project file from a map of areas, or from part of it, with all its fields. Everything else is added to the project.",
            projects::create_project),
        tool("add_table", "Add fields to a project", false,
            "Adds columns of a table (.csv, .xlsx) or of another map to the areas of a project, matched by code.",
            projects::add_table),
        tool("add_flows", "Add flows to a project", false,
            "Adds moves of people between the areas of a project, from a list (origin, destination, count) or a square table. If it needs a decision, it keeps nothing and says what to decide.",
            projects::add_flows),
        tool("describe_project", "Look at a project", true,
            "Shows the areas, fields, flows, sources and results of a project. Without a name it lists the projects there are.",
            projects::describe_project),
        tool("design_zones", "Design zones", false,
            "Groups the areas of a project into a number of zones by one or more goals, keeps the results in the project, and describes the best one. Every zone is in one piece.",
            design::design_zones),
        tool("find_number_of_zones", "Find how many zones to make", false,
            "Tries a range of numbers of zones for the same goals. With one goal of similar values or rates it suggests a number and tests whether there is any pattern; otherwise it shows how well each number does. Then use design_zones.",
            design::find_number_of_zones),
        tool("study_zonings", "Study all or many zonings", false,
            "For small maps: counts the possible zonings, visits all or a fair random sample, says whether the best is proven, and shows how statistics such as a correlation spread over them (the modifiable areal unit problem). Slow on large maps.",
            design::study_zonings),
        tool("describe_run", "Look at a design", true,
            "Shows the settings of a run, also one that the person made, and what it achieved for each goal and zone.",
            design::describe_run),
        tool("check_borders", "Check how certain borders are", true,
            "Compares the best zoning with others that are almost as good, and says which of its borders and zones most of them share.",
            design::check_borders),
        tool("show_zones", "List areas and their zones", true,
            "Lists the zone of each area, for one result of a run. Give a zone or a text to find, or go through all in steps.",
            design::show_zones),
        tool("measure_migration", "Measure migration", true,
            "Needs flows. Works out migration indicators for the areas or the zones of a run, and lists the largest flows. Can fit a distance model (spatial interaction model).",
            migration::measure_migration),
        tool("compare_scales", "Compare migration between scales", false,
            "Needs flows. Shows how migration indicators change with the number of zones, by random zonings at each number.",
            migration::compare_scales),
        tool("export", "Save a result as a file", false,
            "Saves one result of a run as a new file: every area with its zone, or the zones merged into one shape each.",
            design::export),
        tool("check_job", "Wait for a job", true,
            "Waits for a tool that answered \"running\", and gives its result once it is there. Can also cancel it.",
            |_, _: CheckJob, _| input("this is answered elsewhere")),
    ]
}
