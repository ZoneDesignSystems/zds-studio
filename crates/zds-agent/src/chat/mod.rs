//! A conversation between a person and a model that can use the tools. It
//! knows nothing about the window: what happens is told as [`Event`]s.

#[cfg(not(target_family = "wasm"))]
mod claude;
mod compatible;
mod http;

use crate::{Job, Tool, Workshop, data::Picked, tools::tool};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering}}};
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;
use zds_core::Project;

const PROMPT: &str = include_str!("prompt.md");
/// What is different in a browser.
const IN_A_BROWSER: &str = include_str!("browser.md");
/// Answers of the model to one message, so that it cannot go on for ever.
const MOST_TURNS: usize = 40;
/// Downloads that may be offered for one message. More are a model going round in circles.
const MOST_OFFERS: usize = 3;
/// Failures of one tool in a row.
const MOST_FAILURES: usize = 4;

/// Who runs the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    LmStudio,
    Ollama,
    Anthropic,
    OpenAi,
    Google,
    /// Passes on to models of many companies, with one key.
    OpenRouter,
    /// Any other service that speaks like OpenAI.
    Other,
}

/// A model, and how to reach it. The key is kept apart from the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub provider: Provider,
    /// Web address of the service. Empty for the usual one.
    #[serde(default)]
    pub address: String,
    pub model: String,
    #[serde(skip)]
    pub key: Option<String>,
}

impl Model {
    pub fn usual_address(provider: Provider) -> &'static str {
        match provider {
            Provider::LmStudio => "http://127.0.0.1:1234/v1",
            Provider::Ollama => "http://127.0.0.1:11434/v1",
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::Google => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::OpenRouter => "https://openrouter.ai/api/v1",
            Provider::Other => "",
        }
    }

    fn address(&self) -> Result<String, String> {
        let own = self.address.trim().trim_end_matches('/');
        let address = if own.is_empty() { Self::usual_address(self.provider) } else { own };
        let url = url::Url::parse(address).map_err(|_| "The address of the AI service is missing or wrong. Check it in the settings.".to_owned())?;
        // Without encryption, anyone on the way could read the conversation and the key.
        if url.scheme() != "https" && !(url.scheme() == "http" && is_local(&url)) {
            return Err("The address must begin with https://, unless the model runs on this computer.".into());
        }
        Ok(address.to_owned())
    }

    /// Whether nothing leaves this computer.
    pub fn is_local(&self) -> bool {
        self.address().ok().and_then(|a| url::Url::parse(&a).ok()).is_some_and(|u| is_local(&u))
    }

    /// Models that the service offers.
    pub async fn list(&self) -> Result<Vec<String>, String> {
        #[cfg(not(target_family = "wasm"))]
        if self.provider == Provider::Anthropic {
            return claude::list(self).await;
        }
        compatible::list(self).await
    }

    /// Checks that the model answers and can use a tool.
    pub async fn test(&self) -> Result<(), String> {
        let tools = [tool("show_number", "Show a number", true, "Shows a number to the person.", |_, _: TestNumber, _| crate::input("only a test"))];
        let mut talk = Talk::new(self, "Use the tool that you are given.", &tools)?;
        talk.say("Show the number 7 with the tool show_number.".into());
        let calls = talk.answer(&mut |_| ()).await?;
        if calls.iter().any(|c| c.name == "show_number") { Ok(()) } else { Err("The model answers, but did not use a tool when asked. Choose a model that can use tools.".into()) }
    }
}

#[derive(Deserialize, JsonSchema)]
#[expect(dead_code, reason = "only its schema is used")]
struct TestNumber {
    /// The number to show.
    number: i64,
}

fn is_local(url: &url::Url) -> bool {
    url.host_str().is_some_and(|h| h == "localhost" || h.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()))
}

/// A tool that the model wants to use.
#[derive(Clone, Debug, PartialEq)]
struct Call {
    id: String,
    name: String,
    /// `Err` if the model wrote something that is not JSON.
    arguments: Result<Map<String, Value>, String>,
}

struct Done {
    id: String,
    text: String,
    failed: bool,
}

/// What was said so far, in the form that the service wants. What the model
/// said is sent back unchanged, since services check that.
enum Talk {
    #[cfg(not(target_family = "wasm"))]
    Claude(Box<claude::Talk>),
    Compatible(compatible::Talk),
}

impl Talk {
    fn new(model: &Model, prompt: &str, tools: &[Tool]) -> Result<Self, String> {
        Ok(match model.provider {
            #[cfg(target_family = "wasm")]
            Provider::Anthropic => return Err("Claude is only in the desktop app. Here, choose it through OpenRouter.".into()),
            #[cfg(not(target_family = "wasm"))]
            Provider::Anthropic => Self::Claude(Box::new(claude::Talk::new(model, prompt, tools)?)),
            _ => Self::Compatible(compatible::Talk::new(model, prompt, tools)?),
        })
    }

    fn say(&mut self, text: String) {
        match self {
            #[cfg(not(target_family = "wasm"))]
            Self::Claude(t) => t.say(text),
            Self::Compatible(t) => t.say(text),
        }
    }

    fn give(&mut self, done: Vec<Done>) {
        match self {
            #[cfg(not(target_family = "wasm"))]
            Self::Claude(t) => t.give(done),
            Self::Compatible(t) => t.give(done),
        }
    }

    /// Asks for the next answer, and gives the tools it wants to use.
    async fn answer(&mut self, told: &mut (dyn FnMut(&str) + Send)) -> Result<Vec<Call>, String> {
        match self {
            #[cfg(not(target_family = "wasm"))]
            Self::Claude(t) => t.answer(told).await,
            Self::Compatible(t) => t.answer(told).await,
        }
    }
}

/// What the window should show.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// More of the text that the model is writing.
    Text { text: String },
    /// A tool is at work.
    Step { id: String, tool: String, title: String, percent: Option<usize>, state: State, problem: Option<String> },
    /// A question to the person, with answers to choose from.
    Question { question: String, choices: Vec<String> },
    /// Census tables, from which the person can choose.
    Tables { tables: Value },
    /// Migration was measured.
    Migration(crate::panel::Sight),
    /// A project was made or changed.
    Project { path: PathBuf },
    /// The conversation so far, for [`Chat::restore`], in case the engine is stopped. Only in a browser.
    Keep { state: Value },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    Done,
    Failed,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AskPerson {
    /// One short question.
    question: String,
    /// Two to four short answers to choose from, best first. The person can also write something else.
    choices: Vec<String>,
}

pub struct Chat {
    workshop: Arc<Workshop>,
    talk: Talk,
    model: Model,
    /// What the model was last told about the open project.
    context: String,
    /// Set by the person to stop.
    stop: Arc<AtomicBool>,
    /// Lists that were ticked, to number their steps.
    ticks: usize,
    /// The job that the person chose last.
    job: Option<String>,
    /// Its guide, until the model has it.
    guide: Option<String>,
}

impl Chat {
    pub fn new(workshop: Arc<Workshop>, model: Model) -> Result<Self, String> {
        // Waiting for jobs is done here, not by the model.
        let mut tools: Vec<Tool> = crate::tools().into_iter().filter(|t| t.name != "check_job").collect();
        if cfg!(target_family = "wasm") {
            tools.retain(|t| !NEED_FILES.contains(&t.name));
        }
        // These can come from the Design panel.
        tools.iter_mut().for_each(|t| t.optional(&["goals", "zones"]));
        if workshop.desk().is_some() {
            tools.extend(crate::data::tools());
        }
        tools.push(tool("ask_person", "Ask", true, "Asks the person one question and shows answers to choose from. Ends your turn; their answer comes as the next message.", |_, _: AskPerson, _| crate::input("this is answered elsewhere")));
        let prompt = if cfg!(target_family = "wasm") { format!("{PROMPT}\n{IN_A_BROWSER}") } else { PROMPT.to_owned() };
        Ok(Self { talk: Talk::new(&model, &prompt, &tools)?, workshop, model, context: String::new(), stop: Default::default(), ticks: 0, job: None, guide: None })
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The conversation as a service like OpenAI gets it, to look into what a model did. Empty for others.
    pub fn transcript(&self) -> &[Value] {
        match &self.talk {
            #[cfg(not(target_family = "wasm"))]
            Talk::Claude(_) => &[],
            Talk::Compatible(t) => t.messages(),
        }
    }

    /// What [`Self::restore`] needs, with answers that the model has not been given yet.
    fn state(&self, done: &[Done]) -> Value {
        let mut messages = self.transcript().to_vec();
        messages.extend(done.iter().map(compatible::told));
        json!({ "messages": messages, "context": self.context, "ticks": self.ticks, "job": self.job })
    }

    /// Goes on with a conversation that was kept with [`Event::Keep`].
    #[cfg(target_family = "wasm")]
    pub fn restore(&mut self, state: Value) {
        let Talk::Compatible(talk) = &mut self.talk;
        talk.restore(state["messages"].as_array().cloned().unwrap_or_default());
        self.context = state["context"].as_str().unwrap_or_default().into();
        self.ticks = state["ticks"].as_u64().unwrap_or(0) as usize;
        self.job = state["job"].as_str().map(str::to_owned);
    }

    pub fn workshop(&self) -> &Workshop {
        &self.workshop
    }

    /// Setting this stops the answer that is being made.
    pub fn stopper(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Sends what the person wrote, and works until the model has answered.
    /// `context` says what is open in the window.
    pub async fn send(&mut self, text: &str, context: &str, tell: &(dyn Fn(Event) + Send + Sync)) -> Result<(), String> {
        self.stop.store(false, Ordering::Relaxed);
        self.say(text, context);
        let answer = self.go_on(tell).await;
        self.keep(&[], tell);
        answer
    }

    /// Tells the model, with the next message, which job the person chose from
    /// the list, and how it is done. Nothing is said twice.
    pub fn choose_job(&mut self, job: Option<&str>) {
        if self.job.as_deref() == job {
            return;
        }
        self.job = job.map(str::to_owned);
        self.guide = job.and_then(crate::guide::job);
    }

    /// The same for variables that the person ticked. If a project is open they
    /// are offered as they are, and the model is only told what came of it, since
    /// it might mix them up.
    pub async fn send_picked(&mut self, text: &str, context: &str, picked: &[Picked], project: Option<&Path>, tell: &(dyn Fn(Event) + Send + Sync)) -> Result<(), String> {
        self.stop.store(false, Ordering::Relaxed);
        let taken = project.map(|p| Project::open(p).and_then(|p| p.field_names())).transpose().map_err(|e| e.to_string())?.unwrap_or_default();
        let variables = Value::from(crate::data::variables(picked, &taken));
        let Some(project) = project else {
            self.say(&format!("{text}\n[For offer_data, these variables are exactly: {variables}]"), context);
            let answer = self.go_on(tell).await;
            self.keep(&[], tell);
            return answer;
        };
        self.ticks += 1;
        let arguments = json!({ "project": project.display().to_string(), "variables": variables }).as_object().cloned();
        let call = Call { id: format!("ticked_{}", self.ticks), name: "offer_more".into(), arguments: Ok(arguments.expect("it is an object")) };
        let came = match self.work(&call, tell).await {
            Ok(found) => format!("The person has decided, and this came of it: {found}"),
            Err(why) => format!("It did not work: {why}"),
        };
        self.say(&format!("{text}\n[The program itself offered exactly these to the person. Do not offer them again. {came}]"), context);
        let answer = if self.stop.load(Ordering::Relaxed) { Ok(()) } else { self.go_on(tell).await };
        self.keep(&[], tell);
        answer
    }

    fn keep(&self, done: &[Done], tell: &(dyn Fn(Event) + Send + Sync)) {
        if cfg!(target_family = "wasm") {
            tell(Event::Keep { state: self.state(done) });
        }
    }

    fn say(&mut self, text: &str, context: &str) {
        let known = self.context == context;
        self.context = context.to_owned();
        let mut text = if known || context.is_empty() { text.to_owned() } else { format!("[{context}]\n{text}") };
        if let Some(guide) = self.guide.take() {
            text += &format!("\n\n[The person chose this job from a list. Its pages of the guide follow, so do not open them again.]\n{guide}");
        }
        self.talk.say(text);
    }

    /// Lets the model work until it has answered.
    async fn go_on(&mut self, tell: &(dyn Fn(Event) + Send + Sync)) -> Result<(), String> {
        let (mut offers, mut failures) = (0, (String::new(), 0));
        for _ in 0..MOST_TURNS {
            let mut told = |text: &str| tell(Event::Text { text: text.to_owned() });
            let calls = tokio::select! {
                calls = self.talk.answer(&mut told) => calls?,
                _ = stopped(&self.stop) => return Ok(()),
            };
            if calls.is_empty() {
                return Ok(());
            }
            let mut done = Vec::new();
            let mut asked = false;
            let mut circles = None;
            for call in calls {
                let answer = if self.stop.load(Ordering::Relaxed) {
                    Err("the person stopped this".to_owned())
                } else if call.name == "ask_person" {
                    let question = call.arguments.clone().and_then(|a| serde_json::from_value::<AskPerson>(Value::Object(a)).map_err(|e| e.to_string()));
                    question.map(|q| {
                        asked = true;
                        tell(Event::Question { question: q.question, choices: q.choices.into_iter().take(4).collect() });
                        json!("the question is shown; wait for the answer")
                    })
                } else if circles.is_some() {
                    Err("stopped".to_owned())
                } else if call.name.starts_with("offer_") && offers >= MOST_OFFERS {
                    circles = Some("The assistant kept asking for data, so it was paused. Look at what the project holds now, then say what is still missing.");
                    Err("not done: too many downloads for one message".to_owned())
                } else {
                    self.keep(&done, tell);
                    let answer = self.work(&call, tell).await;
                    offers += usize::from(call.name.starts_with("offer_") && answer.is_ok());
                    if answer.is_ok() {
                        failures = (String::new(), 0);
                    } else {
                        let before = if failures.0 == call.name { failures.1 } else { 0 };
                        failures = (call.name.clone(), before + 1);
                    }
                    if failures.1 >= MOST_FAILURES {
                        circles = Some("The assistant tried the same thing several times without success, so it was stopped. Say it in another way, or do one thing at a time.");
                    }
                    answer
                };
                done.push(match answer {
                    Ok(value) => Done { id: call.id, text: value.as_str().map_or_else(|| value.to_string(), str::to_owned), failed: false },
                    Err(message) => Done { id: call.id, text: message, failed: true },
                });
            }
            // Every call gets an answer, also when the person stops, or the talk could not go on.
            self.talk.give(done);
            if let Some(why) = circles {
                return Err(why.into());
            }
            if asked || self.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
        }
        Err("The assistant took too many steps and was stopped. Try a smaller question.".into())
    }

    async fn work(&self, call: &Call, tell: &(dyn Fn(Event) + Send + Sync)) -> Result<Value, String> {
        let title = self.workshop.tools().iter().find(|t| t.name == call.name).map_or(call.name.as_str(), |t| t.title);
        let step = |state, percent| tell(Event::Step { id: call.id.clone(), tool: call.name.clone(), title: title.to_owned(), percent, state, problem: None });
        step(State::Running, None);
        let answer = loop {
            nap().await;
            let answer = match call.arguments.clone().and_then(|a| self.workshop.start(&call.name, a)) {
                Ok(job) => self.wait(&job, &step).await,
                Err(message) => Err(message),
            };
            // Where a tool cannot wait for the person, it runs again once they have decided.
            match self.workshop.desk() {
                Some(desk) if desk.is_waiting() => {
                    #[cfg(target_family = "wasm")]
                    crate::host::until(|| !desk.is_waiting() || self.stop.load(Ordering::Relaxed)).await;
                    if self.stop.load(Ordering::Relaxed) {
                        desk.withdraw();
                        break Err("cancelled".into());
                    }
                }
                _ => break answer,
            }
        };
        let state = if answer.is_ok() { State::Done } else { State::Failed };
        tell(Event::Step { id: call.id.clone(), tool: call.name.clone(), title: title.to_owned(), percent: None, state, problem: answer.as_ref().err().cloned() });
        if call.name == "show_census_variables" && let Ok(found) = &answer {
            tell(Event::Tables { tables: found["tables"].clone() });
        }
        if let Some(sight) = self.workshop.take_seen() {
            tell(Event::Migration(sight));
        }
        if let Some(path) = self.workshop.take_changed() {
            tell(Event::Project { path });
        }
        answer
    }

    async fn wait(&self, job: &Job, step: &impl Fn(State, Option<usize>)) -> Result<Value, String> {
        let mut last = None;
        loop {
            if let Some(answer) = job.take() {
                return answer;
            }
            if self.stop.load(Ordering::Relaxed) {
                job.cancel();
            }
            let (done, all) = job.progress();
            let percent = (all > 0).then(|| 100 * done.min(all) / all);
            if percent != last {
                last = percent;
                step(State::Running, percent);
            }
            nap().await;
        }
    }
}

/// Tools that read files of the person, which a page cannot do by itself.
const NEED_FILES: [&str; 5] = ["describe_file", "check_match", "create_project", "add_table", "add_flows"];

/// Lets other things happen for a moment.
#[cfg(not(target_family = "wasm"))]
async fn nap() {
    tokio::time::sleep(Duration::from_millis(50)).await;
}

#[cfg(target_family = "wasm")]
use crate::host::pause as nap;

#[cfg(not(target_family = "wasm"))]
async fn stopped(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        nap().await;
    }
}

#[cfg(target_family = "wasm")]
async fn stopped(stop: &AtomicBool) {
    crate::host::until(|| stop.load(Ordering::Relaxed)).await
}

/// Arguments as a model wrote them.
fn read_arguments(text: &str) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(text).map_err(|e| format!("the arguments are not a JSON object: {e}"))
}
