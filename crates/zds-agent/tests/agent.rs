//! The tools as an AI program meets them: through MCP, with JSON.

use rmcp::{ServiceExt, model::CallToolRequestParams, service::{RoleClient, RunningService}};
use serde_json::{Value, json};
use std::{fmt::Write, fs, path::Path, time::Duration};
use tempfile::{TempDir, tempdir};
use zds_agent::{Workshop, mcp::Server};

const SIDE: usize = 6;

/// A map of 6 × 6 squares, a table, and flows, where people move only within
/// the left and the right half.
fn data(dir: &Path) {
    let mut features = Vec::new();
    let mut table = String::from("area,people,cases\n");
    let mut flows = String::from("from,to,count\n");
    let code = |x: usize, y: usize| format!("A{x}{y}");
    for x in 0..SIDE {
        for y in 0..SIDE {
            let (a, b) = (x * 1000, y * 1000);
            features.push(json!({
                "type": "Feature", "properties": { "code": code(x, y), "name": format!("Place {x}-{y}") },
                "geometry": { "type": "Polygon", "coordinates": [[[a, b], [a + 1000, b], [a + 1000, b + 1000], [a, b + 1000], [a, b]]] },
            }));
            writeln!(table, "{},{},{}", code(x, y), 100 + 10 * ((x * 7 + y * 3) % 5), if x < SIDE / 2 { 40 } else { 5 }).unwrap();
            for (tx, ty) in (0..SIDE).flat_map(|tx| (0..SIDE).map(move |ty| (tx, ty))) {
                if (tx, ty) != (x, y) && (tx < SIDE / 2) == (x < SIDE / 2) {
                    writeln!(flows, "{},{},{}", code(x, y), code(tx, ty), 1 + (x + ty) % 4).unwrap();
                }
            }
        }
    }
    let map = json!({ "type": "FeatureCollection", "crs": { "type": "name", "properties": { "name": "EPSG:27700" } }, "features": features });
    fs::write(dir.join("map.geojson"), map.to_string()).unwrap();
    fs::write(dir.join("table.csv"), table).unwrap();
    fs::write(dir.join("flows.csv"), flows).unwrap();
    // The same moves, as a table whose columns are the origins.
    fs::write(dir.join("square.csv"), "TO \\ FROM,A00,A01,A02\nA00,-,1,2\nA01,30,-,4\nA02,5,6,-\n").unwrap();
}

struct Agent {
    client: RunningService<RoleClient, ()>,
    folder: TempDir,
}

impl Agent {
    async fn start(patience: Duration) -> Self {
        let folder = tempdir().unwrap();
        data(folder.path());
        let server = Server::new(Workshop::new(folder.path().to_owned()).unwrap()).with_patience(patience);
        let (one, two) = tokio::io::duplex(65536);
        tokio::spawn(async move { server.serve(one).await.unwrap().waiting().await.unwrap() });
        Self { client: ().serve(two).await.unwrap(), folder }
    }

    async fn call(&self, tool: &'static str, arguments: Value) -> Result<Value, String> {
        let Value::Object(arguments) = arguments else { panic!("arguments are an object") };
        let answer = self.client.call_tool(CallToolRequestParams::new(tool).with_arguments(arguments)).await.unwrap();
        let text = answer.content[0].as_text().unwrap().text.clone();
        if answer.is_error == Some(true) { Err(text) } else { Ok(serde_json::from_str(&text).unwrap()) }
    }

    /// As [`Self::call`], asking again while the tool is still running.
    async fn to_end(&self, tool: &'static str, arguments: Value) -> Value {
        let mut answer = self.call(tool, arguments).await.unwrap();
        while answer["status"] == "running" {
            answer = self.call("check_job", json!({ "job": answer["job"] })).await.unwrap();
        }
        answer
    }

    /// A project with the table in it.
    async fn project(&self) {
        self.call("create_project", json!({ "name": "test", "map": "map.geojson", "id_field": "code" })).await.unwrap();
        self.call("add_table", json!({ "project": "test", "file": "table.csv", "code_column": "area" })).await.unwrap();
    }
}

const USUAL: Duration = Duration::from_secs(120);

#[tokio::test(flavor = "multi_thread")]
async fn tools_have_plain_schemas_and_say_what_they_change() {
    let agent = Agent::start(USUAL).await;
    let tools = agent.client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 17);
    for tool in &tools {
        let schema = serde_json::to_string(&tool.input_schema).unwrap();
        for hard in ["$ref", "$defs", "anyOf", "oneOf", "\"null\"", "$schema"] {
            assert!(!schema.contains(hard), "{} has {hard}: {schema}", tool.name);
        }
        assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
        for (name, property) in tool.input_schema["properties"].as_object().unwrap() {
            assert!(property["description"].is_string(), "{} does not explain {name}", tool.name);
        }
        let hints = tool.annotations.as_ref().unwrap();
        assert_eq!(hints.destructive_hint, Some(false));
    }
    let design = tools.iter().find(|t| t.name == "design_zones").unwrap();
    assert_eq!(design.input_schema["required"], json!(["zones", "project", "name", "goals"]));
    assert_eq!(design.input_schema["properties"]["goals"]["items"]["properties"]["kind"]["enum"].as_array().unwrap().len(), 4);
    // All that a model must keep in mind, before any work.
    let size = serde_json::to_string(&tools).unwrap().len();
    assert!(size < 23_000, "{size} characters");
    assert!(agent.client.peer_info().unwrap().instructions.as_ref().unwrap().contains("Without flows, say so"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_map_and_a_table_are_enough_to_design_zones() {
    let agent = Agent::start(USUAL).await;
    let map = agent.call("describe_file", json!({ "file": "map.geojson" })).await.unwrap();
    assert_eq!((&map["kind"], &map["areas"]), (&json!("map"), &json!(36)));
    assert_eq!(map["fields"][0]["different_in_every_row"], true);
    let same = agent.call("check_match", json!({ "file": "map.geojson", "field": "code", "other_file": "table.csv", "other_field": "area" })).await.unwrap();
    assert_eq!((&same["in_both"], &same["verdict"]), (&json!(36), &json!("every code matches")));
    agent.project().await;

    let goals = json!([{ "kind": "equal_totals", "field": "people" }]);
    let made = agent.call("design_zones", json!({ "project": "test", "name": "equal", "zones": 4, "goals": goals, "starts": 20, "compactness": null })).await.unwrap();
    let sum: i64 = made["zone_list"].as_array().unwrap().iter().map(|z| z["total people"].as_i64().unwrap()).sum();
    let told: i64 = fs::read_to_string(agent.folder.path().join("table.csv")).unwrap().lines().skip(1).map(|l| l.split(',').nth(1).unwrap().parse::<i64>().unwrap()).sum();
    assert_eq!(sum, told);
    assert_eq!(made["goals"][0]["mean_zone"], json!(told as f64 / 4.0).as_f64().map(|m| if m.fract() == 0.0 { json!(m as i64) } else { json!(m) }).unwrap());
    assert!(made["goals"][0]["furthest_from_mean_percent"].as_f64().unwrap() < 5.0, "{made}");

    let place = agent.call("show_zones", json!({ "project": "test", "run": 1, "find": "place 0-0", "name_field": "name" })).await.unwrap();
    assert_eq!((&place["count"], &place["areas"][0]["area"]), (&json!(1), &json!("A00")));
    let zone = agent.call("show_zones", json!({ "project": "test", "run": 1, "zone": 1 })).await.unwrap();
    assert_eq!(zone["count"], made["zone_list"][0]["areas"]);

    let saved = agent.call("export", json!({ "project": "test", "run": 1, "what": "areas_with_zones", "format": "csv" })).await.unwrap();
    assert_eq!(fs::read_to_string(saved["saved"].as_str().unwrap()).unwrap().lines().count(), 37);
    let again = agent.call("export", json!({ "project": "test", "run": 1, "what": "areas_with_zones", "format": "csv" })).await.unwrap();
    assert_ne!(saved, again, "a file is never replaced");

    let none = agent.call("measure_migration", json!({ "project": "test", "flows": "2020" })).await.unwrap_err();
    assert!(none.contains("zones can still be designed"), "{none}");
    let list = agent.call("describe_project", json!({})).await.unwrap();
    assert_eq!(list["projects_newest_first"], json!(["test"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_number_of_zones_is_suggested_where_there_is_a_pattern() {
    let agent = Agent::start(USUAL).await;
    agent.project().await;
    let goals = json!([{ "kind": "similar_rates", "field": "cases", "divide_by": "people" }]);
    // Counts alone are not compared, unless they are said to be no counts.
    let alone = |per: Value| json!({ "project": "test", "name": "alone", "zones": 3, "starts": 2, "goals": [{ "kind": "similar_values", "field": "cases", "divide_by": per }] });
    let told = agent.call("design_zones", alone(Value::Null)).await.unwrap_err();
    assert!(told.contains("looks like a count") && told.contains("can be the total: people"), "{told}");
    agent.call("design_zones", alone("none".into())).await.unwrap();
    agent.call("design_zones", alone("people".into())).await.unwrap();
    let found = agent.call("find_number_of_zones", json!({ "project": "test", "name": "rates", "goals": goals, "to": 6, "starts": 10 })).await.unwrap();
    // The table has two halves with very different rates.
    assert_eq!(found["suggested"]["zones"], 2, "{found}");
    assert_eq!(found["shuffled_maps_as_patterned"], "0 of 19");
    let made = agent.call("design_zones", json!({ "project": "test", "name": "halves", "zones": 2, "goals": goals, "starts": 5 })).await.unwrap();
    let rates: Vec<f64> = made["zone_list"].as_array().unwrap().iter().map(|z| z["cases per 100 people"].as_f64().unwrap()).collect();
    let first = &made["zone_list"][0];
    assert!((rates[0] - 100.0 * first["total cases"].as_f64().unwrap() / first["total people"].as_f64().unwrap()).abs() < 1e-3);
    assert_eq!(made["goals"][0]["highest_zone_per_100"].as_f64().unwrap(), rates[0].max(rates[1]));
    let goals = json!([{ "kind": "equal_totals", "field": "people" }]);
    let found = agent.call("find_number_of_zones", json!({ "project": "test", "name": "equal", "goals": goals, "to": 4, "starts": 5 })).await.unwrap();
    assert!(found["suggested"].is_null() && found["note"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn flows_open_the_way_to_migration() {
    let agent = Agent::start(USUAL).await;
    agent.project().await;
    let kept = agent.call("add_flows", json!({ "project": "test", "name": "moves", "file": "flows.csv", "population": "people" })).await.unwrap();
    assert_eq!((&kept["kept"], &kept["read"]["layout"]["count_column"]), (&json!(true), &json!("count")));
    let goals = json!([{ "kind": "keep_moves_inside", "field": "moves" }]);
    let made = agent.call("design_zones", json!({ "project": "test", "name": "halves", "zones": 2, "goals": goals, "starts": 20 })).await.unwrap();
    assert_eq!(made["goals"][0]["moves_inside_percent"], 100);
    let found = agent.call("measure_migration", json!({ "project": "test", "flows": "moves", "run": 1, "save": true })).await.unwrap();
    assert_eq!((&found["places"], &found["rates_are_for"]), (&json!(2), &json!("people")));
    assert!(Path::new(found["saved"][0].as_str().unwrap()).is_file());
    let areas = agent.call("measure_migration", json!({ "project": "test", "flows": "moves", "distance_model": "exponential" })).await.unwrap();
    assert!(areas["distance_model"]["beta"].is_number());
    // The only flows need no name, and an indicator can be had for every place.
    let rates = agent.call("measure_migration", json!({ "project": "test", "run": 1, "indicator": "outflow rate" })).await.unwrap();
    let list = rates["by_place"]["from_highest"].as_array().unwrap();
    assert_eq!((list.len(), &rates["by_place"]["indicator"]), (2, &json!("Outflow rate")), "{rates}");
    assert!(list[0][0].as_str().unwrap().starts_with("zone ") && list[0][1].as_f64() >= list[1][1].as_f64());
    assert_eq!(rates["net_by_place"]["indicator"], "Net migration rate");
    let named = agent.call("measure_migration", json!({ "project": "test", "indicator": "L_InFlows" })).await.unwrap();
    assert!(named["by_place"]["from_highest"][0][0].as_str().unwrap().starts_with("Place "), "{named}");
    let wrong = agent.call("measure_migration", json!({ "project": "test", "indicator": "happiness" })).await.unwrap_err();
    assert!(wrong.contains("Net migration rate"), "{wrong}");
    let scales = agent.call("compare_scales", json!({ "project": "test", "flows": "moves", "from": 4, "to": 36, "step": 8, "zonings": 10 })).await.unwrap();
    assert!(!scales["indicators"].as_array().unwrap().is_empty());
    let own = agent.call("compare_scales", json!({ "project": "test", "runs": [1] })).await.unwrap();
    assert!(own["note"].is_string() && !own["indicators"].as_array().unwrap().is_empty(), "{own}");
    assert!(agent.call("compare_scales", json!({ "project": "test", "runs": [1], "from": 4 })).await.unwrap_err().contains("leave them out"));
    let beta = |likely: bool| agent.call("measure_migration", json!({ "project": "test", "distance_model": "power", "most_likely_beta": likely }));
    let (usual, likely) = (beta(false).await.unwrap(), beta(true).await.unwrap());
    assert_ne!(usual["distance_model"]["beta"], likely["distance_model"]["beta"]);
    // The flows have no moves inside areas, so they cannot be modelled.
    let inside = agent.call("measure_migration", json!({ "project": "test", "distance_model": "power", "model_inside": true })).await;
    assert!(inside.is_err(), "{inside:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn finer_methods_can_be_used() {
    let agent = Agent::start(USUAL).await;
    let part = json!({ "name": "test", "map": "map.geojson", "id_field": "code", "keep_field": "code", "keep_values": ["A0*", "A1*", "A3*", "A2*"] });
    agent.call("create_project", part).await.unwrap();
    agent.call("add_table", json!({ "project": "test", "file": "table.csv", "code_column": "area" })).await.unwrap();
    let goals = |other: bool| json!([{ "kind": "similar_rates", "field": "cases", "divide_by": "people", "other_measure": other }]);
    let made = agent.call("design_zones", json!({ "project": "test", "name": "chi", "zones": 2, "goals": goals(true), "starts": 10 })).await.unwrap();
    let seen = agent.call("describe_run", json!({ "project": "test", "run": made["run"] })).await.unwrap();
    assert!(seen["settings"]["goals"].as_str().unwrap().contains("chi-square"), "{seen}");
    // The two halves differ much, so every good zoning has the same border.
    let borders = agent.call("check_borders", json!({ "project": "test", "run": made["run"] })).await.unwrap();
    assert_eq!((&borders["of_the_borders_of_the_best_zoning"]["certain_percent"], &borders["exact"]), (&json!(100), &json!(false)), "{borders}");
    let found = agent.call("find_number_of_zones", json!({ "project": "test", "name": "aic", "goals": goals(false), "to": 4, "starts": 5, "aic": true })).await.unwrap();
    assert!(found["percent_of_random_zones_left_by_number"][0]["aic"].is_number(), "{found}");
    let studies = agent.to_end("study_zonings", json!({ "project": "test", "name": "all", "zones": 2, "up_to": 3, "goals": goals(false), "x": "cases", "x_divide_by": "people", "y": "people", "size": "people" })).await;
    let all = studies["studies_by_number_of_zones"].as_array().unwrap();
    assert_eq!((all.len(), &all[1]["zones"], &all[0]["all_were_visited"]), (2, &json!(3), &json!(true)), "{studies}");
    let exact = agent.call("check_borders", json!({ "project": "test", "study": all[0]["study"] })).await.unwrap();
    assert_eq!(exact["exact"], true, "{exact}");
    assert!(agent.call("check_borders", json!({ "project": "test" })).await.unwrap_err().contains("either"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_square_table_is_kept_only_once_its_direction_is_told() {
    let agent = Agent::start(USUAL).await;
    agent.project().await;
    let asked = agent.call("add_flows", json!({ "project": "test", "name": "square", "file": "square.csv" })).await.unwrap();
    assert_eq!(asked["kept"], false);
    assert!(asked["decide"][0].as_str().unwrap().contains("TO \\\\ FROM") || asked["decide"][0].as_str().unwrap().contains(r"TO \ FROM"), "{asked}");
    let told = agent.call("add_flows", json!({ "project": "test", "name": "square", "file": "square.csv", "columns_are_origins": true })).await.unwrap();
    assert_eq!((&told["kept"], &told["read"]["largest"][0]), (&json!(true), &json!("30 moved from A00 to A01")));
}

#[tokio::test(flavor = "multi_thread")]
async fn long_work_is_answered_in_steps_and_can_be_stopped() {
    let agent = Agent::start(Duration::ZERO).await;
    agent.to_end("create_project", json!({ "name": "test", "map": "map.geojson", "id_field": "code" })).await;
    agent.to_end("add_table", json!({ "project": "test", "file": "table.csv", "code_column": "area" })).await;
    let goals = json!([{ "kind": "equal_totals", "field": "people" }]);
    let long = |to: usize| json!({ "project": "test", "name": "long", "goals": goals, "starts": 1000, "to": to });
    let answer = agent.call("find_number_of_zones", long(6)).await.unwrap();
    assert_eq!(answer["status"], "running", "{answer}");
    let mut end = agent.call("check_job", json!({ "job": answer["job"] })).await.unwrap();
    while end["status"] == "running" {
        end = agent.call("check_job", json!({ "job": end["job"] })).await.unwrap();
    }
    assert_eq!(end["tried"], json!([2, 6]));

    // Far more zonings than can be visited before the next call.
    let study = json!({ "project": "test", "name": "study", "zones": 6, "goals": goals, "x": "cases", "x_divide_by": "people" });
    let running = agent.call("study_zonings", study).await.unwrap();
    assert_eq!(running["status"], "running", "{running}");
    let mut end = agent.call("check_job", json!({ "job": running["job"].to_string(), "cancel": true })).await;
    while let Ok(still) = &end {
        assert_eq!(still["status"], "running");
        end = agent.call("check_job", json!({ "job": still["job"] })).await;
    }
    assert!(end.unwrap_err().contains("cancelled"));
    assert!(agent.call("check_job", json!({ "job": 99 })).await.unwrap_err().contains("no running job"));
}

#[tokio::test(flavor = "multi_thread")]
async fn tools_stay_in_their_folder_and_explain_mistakes() {
    let agent = Agent::start(USUAL).await;
    agent.project().await;
    let elsewhere = tempdir().unwrap();
    let other = elsewhere.path().join("other.gpkg");
    fs::copy(agent.folder.path().join("test.gpkg"), &other).unwrap();
    let before = fs::read(&other).unwrap();
    assert_eq!(agent.call("describe_project", json!({ "project": other })).await.unwrap()["areas"], 36);
    let goals = json!([{ "kind": "equal_totals", "field": "people" }]);
    let design = |project: Value, goals: &Value| json!({ "project": project, "name": "n", "zones": 3, "goals": goals });
    let refused = agent.call("design_zones", design(json!(other), &goals)).await.unwrap_err();
    assert!(refused.contains("can only be read"), "{refused}");
    assert_eq!(fs::read(&other).unwrap(), before);

    for name in ["../out", r"a\b", "C:x", "con", "", ".hidden"] {
        let error = agent.call("create_project", json!({ "name": name, "map": "map.geojson", "id_field": "code" })).await.unwrap_err();
        assert!(error.contains("a name may have"), "{name}: {error}");
    }
    let taken = agent.call("create_project", json!({ "name": "test", "map": "map.geojson", "id_field": "code" })).await.unwrap_err();
    assert!(taken.contains("already exists"), "{taken}");
    for far in [r"\\server\share\map.shp", "//server/share/map.shp"] {
        assert!(agent.call("describe_file", json!({ "file": far })).await.unwrap_err().contains("other computers"));
    }

    let error = agent.call("design_zones", design(json!("test"), &json!([{ "kind": "equal_totals", "field": "nobody" }]))).await.unwrap_err();
    assert!(error.contains("the fields are"), "{error}");
    let error = agent.call("design_zones", json!({ "project": "test", "name": "n", "zones": 3, "goals": goals, "min_areas": 5 })).await.unwrap_err();
    assert!(error.contains("no argument min_areas") && error.contains("fewest_areas"), "{error}");
    let error = agent.call("design_zones", design(json!("test"), &json!([{ "kind": "similar_rates", "field": "cases" }]))).await.unwrap_err();
    assert!(error.contains("needs divide_by"), "{error}");
    let error = agent.call("show_zones", json!({ "project": "test", "run": 5 })).await.unwrap_err();
    assert!(error.contains("no runs yet"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn part_of_a_map_can_be_used() {
    let agent = Agent::start(USUAL).await;
    let part = json!({ "name": "left", "map": "map.geojson", "id_field": "code", "keep_field": "code", "keep_values": ["A0*", "A1*"] });
    let made = agent.call("create_project", part).await.unwrap();
    assert_eq!((&made["areas"], &made["part_of_the_map"]), (&json!(12), &json!("only areas where code is A0* or A1*")));
    let half = json!({ "name": "x", "map": "map.geojson", "id_field": "code", "keep_field": "code" });
    assert!(agent.call("create_project", half).await.unwrap_err().contains("belong together"));
}
