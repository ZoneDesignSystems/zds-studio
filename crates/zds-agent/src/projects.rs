//! Making projects and putting data into them.

use crate::{Answer, Workshop, files::{add_fields, clip, system}, input, plain_name, short};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use zds_core::{ContiguitySpec, Control, Crs, Error, Fields, Only, Project, ReadOptions, flows::{FlowOptions, FlowReport, look_at_flows}, table::{Column, Value as Cell}};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateProject {
    /// Name for the project, such as "Wales 12 regions".
    name: String,
    /// The map file with the areas.
    map: String,
    /// Field with a different code for each area. Other data are matched by it.
    id_field: String,
    /// To use only part of the map: the field that tells the parts apart, such as a region or the code of the area.
    keep_field: Option<String>,
    /// To use only part of the map: the values to keep. A star stands for any ending: ["E*", "W*"] keeps codes that begin with E or W.
    keep_values: Option<Vec<String>>,
    /// Coordinate system, only if the file does not say it, such as EPSG:27700.
    coordinates: Option<String>,
    /// Text encoding of an old shapefile whose text cannot be read, such as windows-1253.
    encoding: Option<String>,
}

pub(crate) fn create_project(workshop: &Workshop, a: CreateProject, _: &Control) -> Answer {
    let path = workshop.folder().join(format!("{}.gpkg", plain_name(&a.name)?));
    let crs = a.coordinates.as_deref().map(Crs::parse).transpose()?;
    let only = match (a.keep_field, a.keep_values) {
        (Some(field), Some(values)) => Some(Only { field, values }),
        (None, None) => None,
        _ => return input("keep_field and keep_values belong together"),
    };
    let options = ReadOptions { id_field: Some(a.id_field), encoding: a.encoding, crs, only };
    let mut project = Project::create(&path, &workshop.file(&a.map)?, &options, &Fields::All)?;
    workshop.touch(&path);
    let mut found = summary(&project)?;
    let layer = project.layer()?;
    let (graph, _) = project.graph(&ContiguitySpec::default(), &layer)?;
    let pieces = graph.components().len();
    found["separate_pieces"] = pieces.into();
    if pieces > 1 {
        found["note"] = "Islands and other separate pieces are linked to their nearest neighbour when zones are designed.".into();
    }
    Ok(found)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddTable {
    /// Name of the project.
    project: String,
    /// The table or map file.
    file: String,
    /// Sheet of an Excel workbook.
    sheet: Option<String>,
    /// Column with the codes of the areas.
    code_column: String,
    /// Columns to add. All, if left out.
    columns: Option<Vec<String>>,
}

pub(crate) fn add_table(workshop: &Workshop, a: AddTable, _: &Control) -> Answer {
    let mut project = workshop.change(&a.project)?;
    let fields = a.columns.map_or(Fields::All, Fields::Named);
    let joined = project.add_sheet(&workshop.file(&a.file)?, a.sheet.as_deref(), Some(&a.code_column), None, &fields)?;
    let mut found = json!({
        "areas_without_a_row": joined.unmatched_units, "rows_left_out": joined.unmatched_rows,
        "added": project.sources()?.pop().map(|s| s.fields),
    });
    if joined.unmatched_units > 0 {
        found["warning"] = "Some areas have no value now, and goals cannot use a field with missing values. Check the codes with check_match.".into();
    }
    Ok(found)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddFlows {
    /// Name of the project.
    project: String,
    /// Name for the flows, such as the year.
    name: String,
    /// The file with the flows.
    file: String,
    /// Sheet of an Excel workbook.
    sheet: Option<String>,
    /// For a list: column with where people moved from.
    origin_column: Option<String>,
    /// For a list: column with where people moved to.
    destination_column: Option<String>,
    /// For a list: column with the number of people.
    count_column: Option<String>,
    /// For a square table: true if each column is a place that people moved from, false if each row is. Look at what the corner of the table says.
    columns_are_origins: Option<bool>,
    /// Leave out moves from or to places that are not on the map, such as totals and other countries.
    #[serde(default)]
    leave_out_other_places: bool,
    /// Add up rows with the same origin and destination, such as separate rows for women and men.
    #[serde(default)]
    add_repeats: bool,
    /// Take negative numbers as 0.
    #[serde(default)]
    zero_negatives: bool,
    /// Field of the project with the population of the same year, for rates.
    population: Option<String>,
}

pub(crate) fn add_flows(workshop: &Workshop, a: AddFlows, _: &Control) -> Answer {
    let mut project = workshop.change(&a.project)?;
    let path = workshop.file(&a.file)?;
    let mut options = FlowOptions {
        sheet: a.sheet, origin: a.origin_column, destination: a.destination_column, movers: a.count_column, code_field: None,
        swap: a.columns_are_origins == Some(true), leave_out: a.leave_out_other_places, add_repeats: a.add_repeats,
        zero_negatives: a.zero_negatives, population: a.population,
    };
    let look = look_at_flows(&path, &project.layer()?, &options)?;
    let Some(report) = look.report else {
        let columns: Vec<_> = look.columns.iter().take(40).map(|c| clip(c)).collect();
        return input(format!("{}; the columns are {}", look.error.unwrap_or_default(), columns.join(", ")));
    };
    options.code_field = look.code_field;
    let mut decide = report.problems(&options);
    if report.columns.is_some() && a.columns_are_origins.is_some() {
        return input("this is a list, not a square table; choose origin_column and destination_column instead of columns_are_origins");
    }
    if report.columns.is_none() && a.columns_are_origins.is_none() {
        let corner = report.corner.as_deref().map_or("The corner of the table is empty".into(), |c| format!("The corner of the table says \"{}\"", clip(c)));
        decide.push(format!("{corner}. Say with columns_are_origins whether each column is a place that people moved from. If the file does not tell, ask the person."));
    }
    let mut found = json!({ "kept": decide.is_empty(), "read": describe_flows(&report) });
    if decide.is_empty() {
        project.add_flows(&a.name, &path, &options, false)?;
    } else {
        found["decide"] = decide.into();
    }
    Ok(found)
}

fn describe_flows(r: &FlowReport) -> Value {
    json!({
        "layout": match &r.columns {
            Some([o, d, n]) => json!({ "kind": "list", "origin_column": o, "destination_column": d, "count_column": n }),
            None => json!({ "kind": "square table" }),
        },
        "moved_between_areas": short(r.between),
        "moved_inside_areas": short(r.inside),
        "from_other_places": short(r.arriving),
        "to_other_places": short(r.leaving),
        "other_places": r.outside.iter().take(8).map(|o| json!({ "code": clip(&o.code), "count": short(o.movers), "side": if o.is_origin { "origin" } else { "destination" } })).collect::<Vec<_>>(),
        "areas_without_flows": r.unused_areas,
        "largest": r.largest.iter().map(|(a, b, n)| format!("{} moved from {a} to {b}", short(*n))).collect::<Vec<_>>(),
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DescribeProject {
    /// Name of the project, or full path of one elsewhere. Left out, the projects are listed.
    project: Option<String>,
}

pub(crate) fn describe_project(workshop: &Workshop, a: DescribeProject, _: &Control) -> Answer {
    let Some(name) = a.project else {
        let mut names: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(workshop.folder())?
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let project = path.extension()?.eq_ignore_ascii_case("gpkg");
                project.then_some((path.metadata().and_then(|m| m.modified()).ok()?, path.file_stem()?.to_string_lossy().into_owned()))
            })
            .collect();
        names.sort_by(|a, b| b.cmp(a));
        let count = names.len();
        return Ok(json!({ "folder": workshop.folder(), "count": count, "projects_newest_first": names.into_iter().take(50).map(|n| n.1).collect::<Vec<_>>() }));
    };
    summary(&workshop.look(&name)?)
}

/// Groups of fields that hold the same numbers under different names.
fn same_numbers(columns: &[Column]) -> Vec<Vec<&str>> {
    let mut groups: Vec<(&Column, Vec<&str>)> = Vec::new();
    // Fields of zeros or without numbers are no sign of a mistake.
    let holds = |c: &Column| c.values.iter().any(|v| matches!(v, Cell::Integer(n) if *n != 0) || matches!(v, Cell::Number(n) if *n != 0.0));
    for column in columns.iter().filter(|c| holds(c)) {
        match groups.iter_mut().find(|g| g.0.values == column.values) {
            Some(group) => group.1.push(&column.name),
            None => groups.push((column, vec![&column.name])),
        }
    }
    groups.into_iter().map(|g| g.1).filter(|g| g.len() > 1).collect()
}

pub(crate) fn summary(project: &Project) -> Result<Value, Error> {
    let layer = project.layer()?;
    let runs = project.runs()?;
    let mut found = json!({ "file": project.path(), "areas": layer.len(), "coordinates": system(layer.crs.as_ref()) });
    if let Some(only) = project.map_only()? {
        found["part_of_the_map"] = format!("only areas where {only}").into();
    }
    add_fields(&mut found, &layer.columns);
    let same = same_numbers(&layer.columns);
    if !same.is_empty() {
        found["fields_with_the_same_numbers"] = same.iter().map(|g| g.join(" = ")).collect();
        found["warning_about_them"] = "Fields with different names hold the same numbers, so some names are wrong: often a total under the name of a part of it. Do not use them by their names; tell the person.".into();
    }
    found["flows"] = project.flow_sets()?.into_iter().map(|f| json!({ "name": f.name, "moved_between_areas": short(f.report.between), "population": f.options.population })).collect();
    found["sources"] = project.sources()?.into_iter().map(|s| s.path.display().to_string()).chain(project.flow_sets()?.into_iter().map(|f| f.path)).collect();
    // The newest matter most.
    found["runs"] = runs.iter().rev().take(15).map(|r| {
        json!({ "run": r.id, "name": r.scenario, "zones": r.spec.zones, "goals": r.spec.criteria.iter().map(|c| c.aim.to_string()).collect::<Vec<_>>(), "results": r.solutions })
    }).collect();
    Ok(found)
}
