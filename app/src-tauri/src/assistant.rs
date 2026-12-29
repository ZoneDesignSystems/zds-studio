//! The assistant: a conversation with a model that the person chose. Keys are
//! kept by the operating system, never in a file, and never given to the window.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering}}};
use tauri::{AppHandle, Manager, State, ipc::Channel};
use tauri_plugin_opener::OpenerExt;
use zds_agent::{Workshop, chat::{Chat, Model}, data::{Categories, Desk, Picked, categories}, panel::{MovesPanel, Panel, describe}};
use zds_core::Spec;

type Answer<T> = Result<T, String>;

pub struct Assistant {
    /// Locked while an answer is made.
    chat: tokio::sync::Mutex<Option<Chat>>,
    stop: Mutex<Option<Arc<AtomicBool>>>,
    desk: Arc<Desk>,
    /// Where offers are shown: the window that sent the last message.
    window: Arc<Mutex<Option<Channel<Value>>>>,
}

fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

impl Default for Assistant {
    fn default() -> Self {
        let window: Arc<Mutex<Option<Channel<Value>>>> = Default::default();
        let shown = window.clone();
        let desk = Desk::new(move |offer| {
            if let Some(window) = open(&shown).as_ref() {
                let _ = window.send(json!({ "kind": "offer", "offer": offer }));
            }
        });
        Self { chat: Default::default(), stop: Default::default(), desk: Arc::new(desk), window }
    }
}

fn settings_file(handle: &AppHandle) -> Answer<PathBuf> {
    Ok(handle.path().app_config_dir().map_err(|e| e.to_string())?.join("assistant.json"))
}

/// The key belongs to the address, so that it is never sent to another.
fn key_entry(model: &Model) -> Answer<keyring::Entry> {
    let own = model.address.trim().trim_end_matches('/');
    let address = if own.is_empty() { Model::usual_address(model.provider) } else { own };
    keyring::Entry::new("studio.zds.desktop", address).map_err(|e| format!("The key store of this computer cannot be used: {e}"))
}

/// Adds the key that was typed, or else the one that was kept.
fn with_key(mut model: Model, typed: Option<String>) -> Model {
    let typed = typed.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
    model.key = typed.or_else(|| key_entry(&model).ok()?.get_password().ok());
    model
}

#[derive(Serialize)]
pub struct Settings {
    model: Option<Model>,
    /// Nothing leaves this computer.
    local: bool,
    /// Where projects and data are saved.
    folder: Option<PathBuf>,
}

fn read_settings(handle: &AppHandle) -> Option<Model> {
    serde_json::from_slice(&std::fs::read(settings_file(handle).ok()?).ok()?).ok()
}

#[tauri::command(async)]
pub fn assistant_settings(handle: AppHandle) -> Settings {
    let model = read_settings(&handle);
    Settings { local: model.as_ref().is_some_and(Model::is_local), model, folder: Workshop::usual_folder() }
}

#[tauri::command(async)]
pub fn assistant_has_key(model: Model) -> bool {
    with_key(model, None).key.is_some()
}

#[tauri::command]
pub async fn assistant_models(model: Model, key: Option<String>) -> Answer<Vec<String>> {
    with_key(model, key).list().await
}

#[tauri::command]
pub async fn test_assistant(model: Model, key: Option<String>) -> Answer<()> {
    with_key(model, key).test().await
}

/// Saves the choice of model. An empty key removes the one that was kept.
#[tauri::command(async)]
pub fn save_assistant(handle: AppHandle, model: Model, key: Option<String>) -> Answer<Settings> {
    if let Some(key) = key {
        let entry = key_entry(&model)?;
        let kept = if key.trim().is_empty() { entry.delete_credential() } else { entry.set_password(key.trim()) };
        match kept {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(format!("The key could not be kept: {e}")),
        }
    }
    let file = settings_file(&handle)?;
    let write = || {
        std::fs::create_dir_all(file.parent().expect("it is in a folder"))?;
        std::fs::write(&file, serde_json::to_vec_pretty(&model)?)
    };
    write().map_err(|e: std::io::Error| format!("The settings could not be saved: {e}"))?;
    Ok(assistant_settings(handle))
}

/// What the window shows.
#[derive(Deserialize)]
pub struct Shown {
    /// In words, for the model.
    context: String,
    /// The project that is open.
    project: Option<PathBuf>,
    /// Settings in the Design panel, if anything was set there.
    panel: Option<Panel>,
    /// The design on the map, such as "run 3", and its settings.
    design: Option<(String, Spec)>,
    /// Settings in the Migration panel.
    moves: Option<MovesPanel>,
}

/// Jobs that the assistant has a guide for.
#[tauri::command]
pub fn assistant_jobs() -> Vec<zds_agent::guide::Job> {
    zds_agent::guide::jobs()
}

/// Sends a message, and returns when the answer is complete.
#[tauri::command]
pub async fn chat_send(handle: AppHandle, assistant: State<'_, Assistant>, text: String, picked: Option<Vec<Picked>>, job: Option<String>, shown: Shown, events: Channel<Value>) -> Answer<()> {
    let mut chat = assistant.chat.try_lock().map_err(|_| "The assistant is still answering.")?;
    let model = with_key(read_settings(&handle).ok_or("Choose a model in the settings first.")?, None);
    // Another model could not go on with what this one said.
    if chat.as_ref().is_none_or(|c| *c.model() != model) {
        let folder = Workshop::usual_folder().ok_or("this computer has no folder for documents")?;
        let workshop = Workshop::new(folder).map_err(|e| e.to_string())?.with_data(assistant.desk.clone());
        *chat = Some(Chat::new(Arc::new(workshop), model)?);
    }
    let chat = chat.as_mut().expect("just made");
    let mut context = shown.context;
    if shown.project.is_some() {
        context += " ";
        context += &describe(shown.panel.as_ref(), shown.design.as_ref().map(|(name, spec)| (name.as_str(), spec)));
    }
    let project = shown.project.clone();
    chat.workshop().welcome(shown.project, shown.panel, shown.moves);
    *open(&assistant.stop) = Some(chat.stopper());
    *open(&assistant.window) = Some(events.clone());
    let tell = move |event| {
        let _ = events.send(serde_json::to_value(event).unwrap_or_default());
    };
    chat.choose_job(job.as_deref());
    match picked.filter(|p| !p.is_empty()) {
        Some(picked) => chat.send_picked(&text, &context, &picked, project.as_deref(), &tell).await,
        None => chat.send(&text, &context, &tell).await,
    }
}

/// The person's decision about an offer: the items to download, or none.
#[tauri::command(async)]
pub fn chat_decide(assistant: State<Assistant>, number: u64, accepted: Vec<usize>) -> bool {
    assistant.desk.decide(number, accepted)
}

/// What can be ticked in one census table.
#[tauri::command]
pub async fn census_categories(dataset: String) -> Answer<Vec<Categories>> {
    // It waits for the service, which only a thread of its own may do.
    tauri::async_runtime::spawn_blocking(move || categories(&dataset)).await.map_err(|e| e.to_string())?
}

/// Opens the page of a data service in the browser, and no other.
#[tauri::command(async)]
pub fn open_source(handle: AppHandle, address: String) -> Answer<()> {
    let known = ["https://www.nomisweb.co.uk/", "https://www.ons.gov.uk/", "https://services1.arcgis.com/"];
    if !known.iter().any(|k| address.starts_with(k)) {
        return Err("this address is not one of the data services".into());
    }
    handle.opener().open_url(address, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn chat_stop(assistant: State<Assistant>) {
    if let Some(stop) = open(&assistant.stop).as_ref() {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Forgets the conversation. Projects and data stay.
#[tauri::command]
pub async fn chat_new(assistant: State<'_, Assistant>) -> Answer<()> {
    if let Some(stop) = open(&assistant.stop).as_ref() {
        stop.store(true, Ordering::Relaxed);
    }
    *assistant.chat.lock().await = None;
    Ok(())
}
