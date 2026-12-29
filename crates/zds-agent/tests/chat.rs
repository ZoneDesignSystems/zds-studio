//! Conversations with a pretend AI service, and, on request, with the real data services.

use serde_json::{Value, json};
use std::{sync::{Arc, Mutex, atomic::Ordering}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};
use zds_agent::{Workshop, chat::{Chat, Event, Model, Provider, State}, data::{Desk, Picked}};

/// Answers one request after another with the given bodies, and keeps what was asked.
async fn service(answers: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        for (status, answer) in answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let body = loop {
                let mut part = [0; 8192];
                let n = stream.read(&mut part).await.unwrap();
                bytes.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                    if body.len() >= length {
                        break body.to_owned();
                    }
                }
            };
            kept.lock().unwrap().push(serde_json::from_str(&body).unwrap_or_default());
            let kind = if status == 200 { "text/event-stream" } else { "application/json" };
            let head = format!("HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", answer.len());
            stream.write_all(head.as_bytes()).await.unwrap();
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (address, asked)
}

fn says(text: &str) -> (u16, String) {
    (200, format!("data: {}\n\ndata: [DONE]\n\n", json!({ "choices": [{ "delta": { "content": text }, "finish_reason": "stop" }] })))
}

fn calls(name: &str, arguments: Value) -> (u16, String) {
    let call = json!({ "index": 0, "id": format!("id_{name}"), "type": "function", "function": { "name": name, "arguments": arguments.to_string() } });
    (200, format!("data: {}\n\ndata: [DONE]\n\n", json!({ "choices": [{ "delta": { "tool_calls": [call] }, "finish_reason": "tool_calls" }] })))
}

struct Room {
    chat: Chat,
    events: Arc<Mutex<Vec<Event>>>,
    folder: tempfile::TempDir,
}

fn room(provider: Provider, address: String) -> Room {
    let folder = tempfile::tempdir().unwrap();
    let workshop = Workshop::new(folder.path().into()).unwrap().with_data(Arc::new(Desk::new(|_| ())));
    let model = Model { provider, address, model: "test".into(), key: Some("secret".into()) };
    Room { chat: Chat::new(Arc::new(workshop), model).unwrap(), events: Default::default(), folder }
}

impl Room {
    async fn send(&mut self, text: &str, context: &str) -> Result<(), String> {
        let events = self.events.clone();
        self.chat.send(text, context, &move |e| events.lock().unwrap().push(e)).await
    }

    /// Four squares in a row.
    fn map(&self) -> String {
        let features: Vec<Value> = (0..4).map(|i| {
            let (x, y) = (i as f64 * 1000.0, 1000.0);
            json!({ "type": "Feature", "properties": { "CODE": format!("A{i}"), "POP": 100 + i }, "geometry": { "type": "Polygon", "coordinates": [[[x, 0.0], [x + 1000.0, 0.0], [x + 1000.0, y], [x, y], [x, 0.0]]] } })
        }).collect();
        let file = self.folder.path().join("map.geojson");
        std::fs::write(&file, json!({ "type": "FeatureCollection", "crs": { "type": "name", "properties": { "name": "EPSG:27700" } }, "features": features }).to_string()).unwrap();
        file.display().to_string()
    }
}

#[tokio::test]
async fn a_model_makes_a_project_and_asks() {
    let mut answers = vec![];
    // The first service does not know the setting for short thinking.
    answers.push((400, json!({ "error": "unknown field" }).to_string()));
    let mut room = room(Provider::LmStudio, "http://127.0.0.1:9".into());
    let map = room.map();
    answers.push(calls("create_project", json!({ "name": "Row", "map": map, "id_field": "CODE" })));
    answers.push(calls("ask_person", json!({ "question": "How many zones?", "choices": ["2", "3"] })));
    answers.push(says("Two zones it is."));
    let (address, asked) = service(answers).await;
    let workshop = Workshop::new(room.folder.path().into()).unwrap().with_data(Arc::new(Desk::new(|_| ())));
    room.chat = Chat::new(Arc::new(workshop), Model { provider: Provider::LmStudio, address, model: "test".into(), key: None }).unwrap();

    room.send("Make zones", "No project is open").await.unwrap();
    room.send("2", "No project is open").await.unwrap();
    let events = room.events.lock().unwrap().clone();
    assert!(matches!(&events[0], Event::Step { state: State::Running, title, .. } if !title.is_empty()));
    assert!(events.iter().any(|e| matches!(e, Event::Step { state: State::Done, .. })), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, Event::Project { path } if path.ends_with("Row.gpkg"))), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, Event::Question { choices, .. } if choices == &["2", "3"])));
    assert!(matches!(events.last(), Some(Event::Text { text }) if text == "Two zones it is."));

    let asked = asked.lock().unwrap();
    assert_eq!(asked[0]["reasoning_effort"], "low");
    assert!(asked[1]["reasoning_effort"].is_null());
    let names: Vec<&str> = asked[1]["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"offer_data") && names.contains(&"design_zones") && !names.contains(&"check_job"), "{names:?}");
    let last = asked[3]["messages"].as_array().unwrap();
    assert_eq!(last[1]["content"], "[No project is open]\nMake zones");
    assert_eq!(last.last().unwrap()["content"], "2");
    // Each call is followed by its answer.
    let roles: Vec<&str> = last.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool", "assistant", "tool", "user"]);
}

#[tokio::test]
async fn what_is_left_out_comes_from_the_design_panel() {
    let mut own = room(Provider::Other, "http://127.0.0.1:9".into());
    let map = own.map();
    let (address, asked) = service(vec![
        calls("create_project", json!({ "name": "Row", "map": map, "id_field": "CODE" })), says("Made."),
        calls("design_zones", json!({ "project": "Row", "name": "as set" })), calls("describe_run", json!({ "project": "Row", "run": 1 })), says("Done."),
    ]).await;
    let workshop = Workshop::new(own.folder.path().into()).unwrap();
    own.chat = Chat::new(Arc::new(workshop), Model { provider: Provider::Other, address, model: "test".into(), key: None }).unwrap();
    own.send("Make it", "").await.unwrap();
    let panel = json!({ "name": "Mine", "find_between": null, "spec": {
        "criteria": [{ "aim": "equal-totals", "field": "POP", "squared": false, "weight": 100 }], "zones": 2, "compactness": 0.3, "runs": 7, "seed": 5, "max_sweeps": 1000,
        "contiguity": { "rule": "queen", "tolerance": null, "link_islands": false }, "annealing": false, "exact_groups": false, "fewest": 1, "balance": true } });
    own.chat.workshop().welcome(Some(own.folder.path().join("Row.gpkg")), Some(serde_json::from_value(panel).unwrap()), None);
    own.send("Run what I set", "").await.unwrap();
    let asked = asked.lock().unwrap();
    let found: Value = serde_json::from_str(asked[4]["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap()).unwrap();
    let set = &found["settings"];
    assert_eq!((&set["goals"], &set["zones"], &set["starts"], &set["seed"]), (&json!("equal_totals of POP, gaps not squared"), &json!("2"), &json!("7"), &json!("5")), "{found}");
    assert_eq!((&set["compactness"], &set["corners_touch"], &set["link_islands"], &set["fewest_areas"]), (&json!("0.3"), &json!("yes"), &json!("no"), &json!("1")));
    // A model is not told that it must give what the panel can give.
    let design = asked[0]["tools"].as_array().unwrap().iter().find(|t| t["function"]["name"] == "design_zones").unwrap();
    assert_eq!(design["function"]["parameters"]["required"], json!(["project", "name"]));
}

#[tokio::test]
async fn ticked_variables_go_round_the_model() {
    let mut own = room(Provider::Other, "http://127.0.0.1:9".into());
    let map = own.map();
    let (address, asked) = service(vec![calls("create_project", json!({ "name": "Row", "map": map, "id_field": "CODE" })), says("Made."), says("These areas have no official codes."), says("Where?")]).await;
    let workshop = Workshop::new(own.folder.path().into()).unwrap().with_data(Arc::new(Desk::new(|_| ())));
    own.chat = Chat::new(Arc::new(workshop), Model { provider: Provider::Other, address, model: "test".into(), key: None }).unwrap();
    own.send("Make it", "").await.unwrap();
    let picked = [Picked { dataset: "NM_2072_1".into(), categories: vec![("tenure".into(), "Owned: Owns outright".into()), ("tenure".into(), "Social rented".into())] }];
    let project = own.folder.path().join("Row.gpkg");
    let events = own.events.clone();
    own.chat.send_picked("Get these", "", &picked, Some(&project), &|e| events.lock().unwrap().push(e)).await.unwrap();
    // The step is shown, and the model hears what came of it.
    assert!(events.lock().unwrap().iter().any(|e| matches!(e, Event::Step { state: State::Failed, tool, .. } if tool == "offer_more")));
    own.chat.send_picked("Get these", "", &picked, None, &|_| ()).await.unwrap();
    let asked = asked.lock().unwrap();
    let last = |i: usize| asked[i]["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_owned();
    assert!(last(2).starts_with("Get these\n[The program itself offered") && last(2).contains("no official UK codes"), "{}", last(2));
    // Without a project the model has to find the place, but gets the variables as they are.
    assert!(last(3).contains(r#""name":"SOCIAL_RENTED""#) && last(3).contains(r#"["tenure: Owned: Owns outright"]"#), "{}", last(3));
}

#[tokio::test]
async fn an_assistant_that_goes_round_in_circles_is_stopped() {
    let again = || calls("describe_project", json!({ "project": "Nothing" }));
    let (address, asked) = service(vec![again(), again(), again(), again(), says("never reached")]).await;
    let mut own = room(Provider::Other, address);
    let why = own.send("Look", "").await.unwrap_err();
    assert!(why.contains("several times without success"), "{why}");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 4);
}

#[tokio::test]
async fn a_model_that_says_nothing_is_asked_once_more() {
    let (address, asked) = service(vec![says(""), says("Here it is."), says("More."), says(""), says("")]).await;
    let mut own = room(Provider::Other, address);
    own.send("Look", "").await.unwrap();
    assert!(matches!(own.events.lock().unwrap().last(), Some(Event::Text { text }) if text == "Here it is."));
    own.send("And?", "").await.unwrap();
    assert!(own.send("And now?", "").await.unwrap_err().contains("empty answer"));
    let asked = asked.lock().unwrap();
    let roles = |i: usize| asked[i]["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(roles(1), ["system", "user", "user"]);
    // The wish was not kept.
    assert_eq!(roles(2), ["system", "user", "assistant", "user"]);
}

#[tokio::test]
async fn a_chosen_job_brings_its_guide_once() {
    let (address, asked) = service(vec![says("Which illness?"), says("Good."), says("Fine.")]).await;
    let mut own = room(Provider::Other, address);
    own.chat.choose_job(Some("rare-cases"));
    own.send("Help me", "").await.unwrap();
    own.chat.choose_job(Some("rare-cases"));
    own.send("Asthma", "").await.unwrap();
    own.chat.choose_job(None);
    own.send("Thanks", "").await.unwrap();
    let asked = asked.lock().unwrap();
    let said: Vec<&str> = asked[2]["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "user").map(|m| m["content"].as_str().unwrap()).collect();
    assert!(said[0].starts_with("Help me\n\n[The person chose this job") && said[0].contains("# Goal: similar rates"));
    assert_eq!(said[1..], ["Asthma", "Thanks"]);
}

#[tokio::test]
async fn mistakes_go_back_to_the_model() {
    let (address, asked) = service(vec![calls("no_such_tool", json!({})), calls("design_zones", json!({ "project": "none" })), says("Sorry."), (401, "{}".into())]).await;
    let mut room = room(Provider::Other, address);
    room.send("Hello", "").await.unwrap();
    let failed = room.events.lock().unwrap().iter().filter(|e| matches!(e, Event::Step { state: State::Failed, .. })).count();
    assert_eq!(failed, 2);
    assert!(asked.lock().unwrap()[2]["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").all(|m| m["content"].as_str().unwrap().starts_with("Error: ")));
    assert!(room.send("Again", "").await.unwrap_err().contains("key"));
}

#[tokio::test]
async fn an_answer_can_be_stopped() {
    // It accepts, and then says nothing.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut room = room(Provider::Other, format!("http://{}", listener.local_addr().unwrap()));
    let stop = room.chat.stopper();
    let sent = tokio::time::timeout(Duration::from_secs(5), room.send("Hello", ""));
    let (sent, _) = tokio::join!(sent, async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        stop.store(true, Ordering::Relaxed);
    });
    sent.unwrap().unwrap();
    assert!(room.events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_loaded_model_of_lm_studio_comes_first() {
    let names = json!({ "data": [{ "id": "big" }, { "id": "text-embedding-x" }, { "id": "small" }] }).to_string();
    let states = json!({ "data": [{ "id": "big", "state": "not-loaded" }, { "id": "small", "state": "loaded" }] }).to_string();
    let model = |address: String| Model { provider: Provider::LmStudio, address: address + "/v1", model: "".into(), key: None };
    let (address, _) = service(vec![(200, names.clone()), (200, states)]).await;
    assert_eq!(model(address).list().await.unwrap(), ["small", "big"]);
    // An older LM Studio does not tell.
    let (address, _) = service(vec![(200, names), (404, "{}".into())]).await;
    assert_eq!(model(address).list().await.unwrap(), ["big", "small"]);
}

#[test]
fn keys_do_not_leave_without_encryption() {
    let model = |address: &str| Model { provider: Provider::Other, address: address.into(), model: "m".into(), key: None };
    let workshop = || Arc::new(Workshop::new(std::env::temp_dir()).unwrap());
    assert!(Chat::new(workshop(), model("http://example.org/v1")).is_err());
    assert!(Chat::new(workshop(), model("")).is_err());
    assert!(Chat::new(workshop(), model("https://example.org/v1")).is_ok());
    assert!(model("http://127.0.0.1:1234/v1").is_local() && model("http://[::1]:1/v1").is_local() && !model("https://example.org").is_local());
    let written = serde_json::to_string(&Model { key: Some("secret".into()), ..model("https://example.org") }).unwrap();
    assert!(!written.contains("secret"));
}

fn claude(events: &[Value]) -> (u16, String) {
    (200, events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap())).collect())
}

fn claude_answer(blocks: &[(Value, Value)], reason: &str) -> (u16, String) {
    let usage = json!({ "input_tokens": 1, "output_tokens": 1 });
    let mut events = vec![json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6", "content": [], "stop_reason": null, "stop_sequence": null, "usage": usage } })];
    for (i, (start, delta)) in blocks.iter().enumerate() {
        events.push(json!({ "type": "content_block_start", "index": i, "content_block": start }));
        if !delta.is_null() {
            events.push(json!({ "type": "content_block_delta", "index": i, "delta": delta }));
        }
        events.push(json!({ "type": "content_block_stop", "index": i }));
    }
    events.push(json!({ "type": "message_delta", "delta": { "stop_reason": reason, "stop_sequence": null }, "usage": { "output_tokens": 1 } }));
    events.push(json!({ "type": "message_stop" }));
    claude(&events)
}

#[tokio::test]
async fn claude_is_given_back_what_it_said() {
    let text = |t: &str| (json!({ "type": "text", "text": "" }), json!({ "type": "text_delta", "text": t }));
    let first = claude_answer(&[
        (json!({ "type": "thinking", "thinking": "", "signature": "" }), json!({ "type": "signature_delta", "signature": "sealed" })),
        text("One moment."),
        (json!({ "type": "tool_use", "id": "toolu_1", "name": "list_files", "input": {} }), json!({ "type": "input_json_delta", "partial_json": "{}" })),
    ], "tool_use");
    let (address, asked) = service(vec![first, claude_answer(&[text("Nothing there.")], "end_turn"), claude_answer(&[], "refusal")]).await;
    let mut room = room(Provider::Anthropic, address);
    room.send("What is there?", "").await.unwrap();
    assert!(room.send("And now?", "").await.unwrap_err().contains("declined"));
    let asked = asked.lock().unwrap();
    assert_eq!(asked[0]["fallbacks"], "default");
    assert_eq!(asked[0]["output_config"]["effort"], "medium");
    assert_eq!(asked[0]["tools"][0]["eager_input_streaming"], true);
    let messages = asked[1]["messages"].as_array().unwrap();
    assert_eq!(messages[1]["content"][0]["signature"], "sealed");
    assert_eq!(messages[2]["content"][0]["type"], "tool_result");
    assert_eq!(messages[2]["content"][0]["tool_use_id"], "toolu_1");
}

/// Asks the real services: cargo test -p zds-agent --features chat -- --ignored
#[test]
#[ignore = "needs the internet"]
fn data_are_found_offered_and_downloaded() {
    let folder = tempfile::tempdir().unwrap();
    let offers = Arc::new(Mutex::new(Vec::new()));
    let (seen, late) = (offers.clone(), Arc::new(std::sync::OnceLock::<std::sync::Weak<Desk>>::new()));
    let own = late.clone();
    let desk = Arc::new(Desk::new(move |offer| {
        let desk = own.get().unwrap().upgrade().unwrap();
        // Everything but the second variable, except for what is refused.
        let take = if offer.adds { (0..offer.items.len()).collect() } else if offer.project == "Refused" { vec![1] } else { (0..offer.items.len()).filter(|i| *i != 2 || offer.project == "Moves").collect() };
        let number = offer.number;
        seen.lock().unwrap().push(offer);
        assert!(desk.decide(number, take));
        assert!(!desk.decide(number, vec![0, 1, 2]));
    }));
    late.set(Arc::downgrade(&desk)).unwrap();
    let workshop = Arc::new(Workshop::new(folder.path().into()).unwrap().with_data(desk));
    let run = |tool: &str, arguments: Value| {
        let job = workshop.start(tool, arguments.as_object().unwrap().clone()).unwrap();
        loop {
            if let Some(answer) = job.take() {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let found = run("find_variables", json!({ "words": "general health" })).unwrap();
    assert!(found["best"].to_string().contains("NM_2055_1"), "{found}");
    let about = run("describe_variables", json!({ "dataset": "NM_2055_1" })).unwrap();
    assert!(about.to_string().contains("Very bad health"), "{about}");

    let health = json!([
        { "name": "BAD", "dataset": "NM_2055_1", "categories": ["Bad health", "Very bad health"] },
        { "name": "GOOD", "dataset": "NM_2055_1", "categories": ["Good health"] },
        { "name": "PEOPLE", "dataset": "NM_2055_1", "categories": ["0"] } ]);
    let refused = run("offer_data", json!({ "project": "Refused", "areas": "lsoa", "places": ["Leeds"], "variables": health })).unwrap();
    assert_eq!(refused["downloaded"], false);
    assert!(!folder.path().join("Data").exists());

    let leeds = run("offer_data", json!({ "project": "Leeds health", "areas": "lsoa", "places": ["Leeds"], "variables": health })).unwrap();
    println!("{leeds:#}");
    assert_eq!(leeds["areas"], 488);
    let files = folder.path().join("Data").join("Leeds health");
    let table = std::fs::read_to_string(files.join("variables.csv")).unwrap();
    assert!(table.starts_with("CODE,BAD,PEOPLE\n") && !table.contains(",,"), "{table}");
    assert_eq!(std::fs::read_to_string(files.join("sources.csv")).unwrap().lines().count(), 4);
    assert!(run("offer_data", json!({ "project": "Leeds health", "areas": "lsoa", "places": ["Leeds"], "variables": health })).unwrap_err().contains("exists"));

    // More for a project that is there, whose own ids are not the official codes.
    let map = files.join("boundaries.geojson").display().to_string();
    run("create_project", json!({ "name": "By name", "map": map, "id_field": "LSOA21NM" })).unwrap();
    let more = json!([{ "name": "BAD", "dataset": "NM_2055_1", "categories": ["Bad health", "Very bad health"] }]);
    let added = run("offer_more", json!({ "project": "By name", "variables": more })).unwrap();
    let total = |v: &Value| v["fields"].as_array().unwrap().iter().find(|f| f["name"] == "BAD").unwrap()["total"].clone();
    assert_eq!(total(&added), total(&leeds));
    assert!(added.get("warning").is_none(), "{added}");
    assert!(run("offer_more", json!({ "project": "By name", "variables": more })).unwrap_err().contains("already"));

    // Without a category nothing is offered, and the same numbers are not added under another name.
    let none = run("offer_more", json!({ "project": "By name", "variables": [{ "name": "ILL", "dataset": "NM_2055_1" }] })).unwrap_err();
    assert!(none.contains("4: Bad health") && none.contains("c2021_health_6"), "{none}");
    let again = json!([{ "name": "ILL", "dataset": "NM_2055_1", "categories": ["4", "5"] }]);
    let same = run("offer_more", json!({ "project": "By name", "variables": again })).unwrap_err();
    assert!(same.contains("same numbers as the field BAD"), "{same}");
    let twice = json!([{ "name": "X", "dataset": "NM_2055_1", "categories": ["2"] }, { "name": "Y", "dataset": "NM_2055_1", "categories": ["2"] }]);
    assert!(run("offer_more", json!({ "project": "By name", "variables": twice })).unwrap_err().contains("X and Y are the same data"));

    // Fields whose names cannot all be right are pointed out.
    let table = files.join("wrong.csv");
    let text = std::fs::read_to_string(files.join("variables.csv")).unwrap();
    let people = text.lines().next().unwrap().split(',').position(|h| h == "PEOPLE").unwrap();
    let rows: Vec<String> = text.lines().enumerate().map(|(i, l)| { let l: Vec<&str> = l.split(',').collect(); if i == 0 { "CODE,ILL,ALL".into() } else { format!("{},{},{}", l[0], l[people], l[people]) } }).collect();
    std::fs::write(&table, rows.join("\n")).unwrap();
    run("create_project", json!({ "name": "Wrong", "map": map, "id_field": "LSOA21CD" })).unwrap();
    run("add_table", json!({ "project": "Wrong", "file": table.display().to_string(), "code_column": "CODE" })).unwrap();
    assert_eq!(run("describe_project", json!({ "project": "Wrong" })).unwrap()["fields_with_the_same_numbers"], json!(["ILL = ALL"]));

    // Districts of 2009 with the codes used then, some of which changed again since.
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/UK_Districts/UK_Districts.shp").display().to_string();
    run("create_project", json!({ "name": "Old codes", "map": old, "id_field": "CODE" })).unwrap();
    let people = json!([{ "name": "PEOPLE", "dataset": "NM_2002_1", "time": "2010", "categories": ["total"] }]);
    let added = run("offer_more", json!({ "project": "Old codes", "variables": people })).unwrap();
    let total = |name: &str| added["fields"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap()["total"].as_f64().unwrap();
    assert!(added.get("warning").is_none(), "{added}");
    assert!((total("PEOPLE") / total("POP2010") - 1.0).abs() < 0.02, "{added}");

    let moves = run("offer_data", json!({ "project": "Moves", "areas": "districts", "places": ["England and Wales"], "variables": [{ "name": "POP", "dataset": "NM_2002_1", "categories": ["total"] }], "moves": true })).unwrap();
    println!("{moves:#}");
    println!("{:#?}", offers.lock().unwrap());
    assert_eq!(moves["areas"], 318);
    assert!(moves.get("warning").is_none());
    assert_eq!(moves["flows"].as_array().unwrap().len(), 1);
    let added = run("offer_more", json!({ "project": "Moves", "variables": [{ "name": "OUT_OF_WORK", "dataset": "NM_162_1", "categories": ["total"] }] })).unwrap();
    assert!(added.get("warning").is_none() && added["fields"].to_string().contains("OUT_OF_WORK"), "{added}");
}

/// Needs no key: the list is public, and a wrong key is refused.
#[tokio::test]
#[ignore = "needs the internet"]
async fn openrouter_lists_models_and_refuses_a_wrong_key() {
    let mut model: Model = serde_json::from_value(json!({ "provider": "open-router", "model": "openai/gpt-oss-120b" })).unwrap();
    let names = model.list().await.unwrap();
    assert!(names.len() > 50 && names.iter().all(|n| n.contains('/') && !n.ends_with(":batch")), "{names:?}");
    model.key = Some("wrong".into());
    assert!(model.test().await.unwrap_err().contains("did not accept the key"));
}
