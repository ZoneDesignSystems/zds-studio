//! The assistant in a browser. An answer is worked out a step at a time: the
//! page calls `talk_on` whenever something came that it may be waiting for.
//! Conversations are kept by the page, since it may have to stop the engine.

use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, path::PathBuf, pin::Pin, sync::{Arc, LazyLock, atomic::{AtomicBool, Ordering}}, task::{Context, Poll, Waker}};
use zds_agent::{Workshop, chat::{Chat, Model}, data::{Desk, Picked, categories}, guide, host, panel::{MovesPanel, Panel, describe}};
use zds_core::Spec;

type Answer = Result<Value, String>;

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// News for the window, as JSON.
    fn news(text: *const u8, length: usize);
}

fn tell(what: &Value) {
    let text = what.to_string();
    // SAFETY: the page only reads the text, before this returns.
    unsafe { news(text.as_ptr(), text.len()) }
}

/// Something that takes many steps, and its number.
struct Work {
    id: u32,
    future: Pin<Box<dyn Future<Output = Answer>>>,
}

thread_local! {
    static WORK: RefCell<Vec<Work>> = const { RefCell::new(Vec::new()) };
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

static DESK: LazyLock<Arc<Desk>> = LazyLock::new(|| Arc::new(Desk::new(|offer| tell(&json!({ "chat": { "kind": "offer", "offer": offer } })))));

/// A model with the key, which is never part of the settings.
#[derive(Deserialize)]
struct Keyed {
    model: Model,
    key: Option<String>,
}

impl Keyed {
    fn whole(self) -> Model {
        Model { key: self.key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()), ..self.model }
    }
}

#[derive(Deserialize)]
struct Shown {
    context: String,
    project: Option<PathBuf>,
    panel: Option<Panel>,
    design: Option<(String, Spec)>,
    moves: Option<MovesPanel>,
}

#[derive(Deserialize)]
struct Message {
    text: String,
    picked: Option<Vec<Picked>>,
    job: Option<String>,
    shown: Shown,
    /// For new projects. Another for each message, since the browser knows projects by their path.
    folder: PathBuf,
    /// The conversation so far.
    state: Option<Value>,
}

fn read<T: serde::de::DeserializeOwned>(given: Value) -> Result<T, String> {
    serde_json::from_value(given).map_err(|e| e.to_string())
}

/// Runs a command of the assistant, or gives `None` if it is not one.
pub fn call(name: &str, given: &Value, watcher: fn(usize, usize)) -> Option<Answer> {
    let given = given.clone();
    Some(match name {
        "assistant_jobs" => Ok(json!(guide::jobs())),
        "census_categories" => categories(given["dataset"].as_str().unwrap_or_default()).map(|c| json!(c)),
        "chat_decide" => read::<Vec<usize>>(given["accepted"].clone()).map(|accepted| DESK.decide(given["number"].as_u64().unwrap_or(0), accepted).into()),
        "chat_stop" => {
            STOP.with_borrow(|stop| stop.iter().for_each(|s| s.store(true, Ordering::Relaxed)));
            Ok(Value::Null)
        }
        "talk" => begin(given, watcher).map(|()| Value::Null),
        "heard" => {
            let status = given["status"].as_u64().map(|s| s as u16);
            host::feed(given["number"].as_u64().unwrap_or(0) as u32, status, given["part"].as_str().map(str::to_owned), given["ended"].as_bool());
            Ok(Value::Null)
        }
        "talk_on" => Ok(go_on().into()),
        _ => return None,
    })
}

/// Begins something that needs answers from the model.
fn begin(given: Value, watcher: fn(usize, usize)) -> Result<(), String> {
    let id = given["id"].as_u64().unwrap_or(0) as u32;
    let model = read::<Keyed>(given["with"].clone())?.whole();
    let future: Pin<Box<dyn Future<Output = Answer>>> = match given["what"].as_str() {
        Some("assistant_models") => Box::pin(async move { model.list().await.map(|names| json!(names)) }),
        Some("test_assistant") => Box::pin(async move { model.test().await.map(|()| Value::Null) }),
        Some("chat_send") => {
            let message = read::<Message>(given["with"].clone())?;
            Box::pin(send(model, message, watcher))
        }
        _ => return Err("there is no such command".into()),
    };
    WORK.with_borrow_mut(|work| work.push(Work { id, future }));
    Ok(())
}

async fn send(model: Model, message: Message, watcher: fn(usize, usize)) -> Answer {
    let Message { text, picked, job, shown, folder, state } = message;
    let workshop = Workshop::new(folder).map_err(|e| e.to_string())?.with_watcher(watcher).with_data(DESK.clone());
    let mut chat = Chat::new(Arc::new(workshop), model)?;
    if let Some(state) = state {
        chat.restore(state);
    }
    let mut context = shown.context;
    if shown.project.is_some() {
        context += " ";
        context += &describe(shown.panel.as_ref(), shown.design.as_ref().map(|(name, spec)| (name.as_str(), spec)));
    }
    let project = shown.project.clone();
    chat.workshop().welcome(shown.project, shown.panel, shown.moves);
    STOP.set(Some(chat.stopper()));
    chat.choose_job(job.as_deref());
    let show = |event| tell(&json!({ "chat": event }));
    match picked.filter(|p| !p.is_empty()) {
        Some(picked) => chat.send_picked(&text, &context, &picked, project.as_deref(), &show).await?,
        None => chat.send(&text, &context, &show).await?,
    }
    Ok(Value::Null)
}

/// Lets everything go on as far as it can. Says whether something only paused,
/// so that it should be called again soon.
fn go_on() -> bool {
    // Pauses are noted anew by whatever goes on now.
    host::take_pause();
    let mut context = Context::from_waker(Waker::noop());
    for mut work in WORK.take() {
        match work.future.as_mut().poll(&mut context) {
            Poll::Ready(done) => tell(&match done {
                Ok(answer) => json!({ "done": work.id, "answer": answer }),
                Err(problem) => json!({ "done": work.id, "problem": problem }),
            }),
            Poll::Pending => WORK.with_borrow_mut(|rest| rest.push(work)),
        }
    }
    host::take_pause()
}
