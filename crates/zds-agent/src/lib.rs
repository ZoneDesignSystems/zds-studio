//! What an AI agent can do with ZDS Studio: a small set of tools that take and
//! give JSON. They know nothing about any provider of models. [`mcp`] offers
//! them to other programs.

#[cfg(feature = "chat")]
pub mod chat;
#[cfg(feature = "chat")]
pub mod data;
mod design;
pub mod panel;
mod files;
pub mod guide;
#[cfg(all(feature = "chat", target_family = "wasm"))]
pub mod host;
mod jobs;
#[cfg(not(target_family = "wasm"))]
pub mod mcp;
mod migration;
mod projects;
mod tools;

pub use jobs::Job;
pub use tools::{Tool, tools};

use serde_json::Value;
use std::{path::{Path, PathBuf}, sync::Mutex};
use zds_core::{Error, Project};

/// The largest maps and designs of the web version: as many areas as England
/// and Wales have LSOAs (Census 2021), and as many zones as they have MSOAs.
/// With the usual settings such a design takes about one to four minutes, on one
/// processor core, which is all that some browsers give.
pub const WEB_MOST_AREAS: usize = 35_672;
pub const WEB_MOST_ZONES: usize = 7_264;

/// What a tool gives back, for the model to read.
pub type Answer = Result<Value, Error>;

/// What every agent should know before it starts.
pub const INSTRUCTIONS: &str = include_str!("instructions.md");

pub(crate) fn input<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Input(message.into()))
}

/// The folder that holds the agent's projects, and the work going on in it.
/// Tools write there and nowhere else, and never replace a file.
pub struct Workshop {
    folder: PathBuf,
    tools: Vec<Tool>,
    jobs: jobs::Jobs,
    /// Held by long searches, which use the whole processor, so that they take turns.
    busy: Mutex<()>,
    /// A project elsewhere that the person has open, and lets the agent add to.
    guest: Mutex<Option<PathBuf>>,
    /// What the Design panel holds for that project.
    panel: Mutex<Option<panel::Panel>>,
    /// The same for the Migration panel.
    moves: Mutex<Option<panel::MovesPanel>>,
    /// Migration that was measured last, until someone asks.
    seen: Mutex<Option<panel::Sight>>,
    /// The project that was made or changed last, until someone asks.
    changed: Mutex<Option<PathBuf>>,
    /// Told how far a tool has come, where nothing else can ask meanwhile.
    watcher: Option<fn(usize, usize)>,
    #[cfg(feature = "chat")]
    desk: Option<std::sync::Arc<data::Desk>>,
}

impl Workshop {
    pub fn new(folder: PathBuf) -> Result<Self, Error> {
        std::fs::create_dir_all(&folder)?;
        Ok(Self {
            folder: std::path::absolute(folder)?, tools: tools(), jobs: Default::default(), busy: Mutex::new(()),
            guest: Mutex::new(None), panel: Mutex::new(None), moves: Mutex::new(None), seen: Mutex::new(None), changed: Mutex::new(None), watcher: None,
            #[cfg(feature = "chat")]
            desk: None,
        })
    }

    pub fn with_watcher(self, watcher: fn(usize, usize)) -> Self {
        Self { watcher: Some(watcher), ..self }
    }

    /// Adds the tools that look for public data. The person at the desk
    /// decides about every download.
    #[cfg(feature = "chat")]
    pub fn with_data(mut self, desk: std::sync::Arc<data::Desk>) -> Self {
        self.tools.extend(data::tools());
        self.desk = Some(desk);
        self
    }

    #[cfg(feature = "chat")]
    pub(crate) fn desk(&self) -> Option<&data::Desk> {
        self.desk.as_deref()
    }

    /// Lets the agent add to the project that is open in the app, wherever it
    /// is, and takes what it leaves out from the Design and Migration panels.
    pub fn welcome(&self, project: Option<PathBuf>, panel: Option<panel::Panel>, moves: Option<panel::MovesPanel>) {
        *self.moves.lock().unwrap_or_else(|e| e.into_inner()) = moves;
        *self.panel.lock().unwrap_or_else(|e| e.into_inner()) = panel;
        *self.guest.lock().unwrap_or_else(|e| e.into_inner()) = project;
    }

    fn is_guest(&self, project: &Project) -> bool {
        self.guest.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|guest| same_place(guest, project.path()))
    }

    /// The Design panel, if this project is the one that is open.
    pub(crate) fn panel(&self, project: &Project) -> Option<panel::Panel> {
        if self.is_guest(project) { self.panel.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { None }
    }

    /// The Migration panel, if this project is the one that is open.
    pub(crate) fn moves(&self, project: &Project) -> Option<panel::MovesPanel> {
        if self.is_guest(project) { self.moves.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { None }
    }

    /// Notes what migration was measured.
    pub(crate) fn saw(&self, sight: panel::Sight) {
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(sight);
    }

    /// Migration that was measured since the last time this was asked.
    pub fn take_seen(&self) -> Option<panel::Sight> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Notes that a project was made or changed.
    pub(crate) fn touch(&self, project: &Path) {
        *self.changed.lock().unwrap_or_else(|e| e.into_inner()) = Some(project.to_owned());
    }

    /// The project that was made or changed since the last time this was asked.
    pub fn take_changed(&self) -> Option<PathBuf> {
        self.changed.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// `ZDS Studio` in the documents of the person who uses the computer.
    #[cfg(not(target_family = "wasm"))]
    pub fn usual_folder() -> Option<PathBuf> {
        Some(dirs::document_dir()?.join("ZDS Studio"))
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn tools(&self) -> &[Tool] {
        &self.tools
    }

    /// A file to read: a full path, or a name in the folder.
    pub(crate) fn file(&self, name: &str) -> Result<PathBuf, Error> {
        let name = name.trim();
        // Opening a file on another computer would send it the person's sign-in.
        if name.starts_with(r"\\") || name.starts_with("//") {
            return input("files on other computers cannot be read; copy the file to this one first");
        }
        let path = self.folder.join(name);
        if path.is_file() { Ok(path) } else { input(format!("there is no file {}", path.display())) }
    }

    /// Path of a new file in the folder. A number is added if the name is taken.
    pub(crate) fn new_file(&self, name: &str, ending: &str) -> Result<PathBuf, Error> {
        let name = plain_name(name)?;
        // In a browser, the page downloads whatever is written there.
        let folder = if cfg!(target_family = "wasm") { Path::new("/out") } else { &self.folder };
        let free = (1..).map(|n| folder.join(if n == 1 { format!("{name}.{ending}") } else { format!("{name}_{n}.{ending}") }));
        Ok(free.into_iter().find(|path| !path.exists()).expect("some number is free"))
    }

    /// Opens a project to look at, wherever it is.
    pub(crate) fn look(&self, name: &str) -> Result<Project, Error> {
        let name = name.trim();
        let ending = if name.to_lowercase().ends_with(".gpkg") { "" } else { ".gpkg" };
        let name = format!("{name}{ending}");
        match self.file(&name) {
            Ok(path) => Project::open(&path),
            // Small models lose their way in a long path, but get its end right.
            Err(e) => match self.nearby(&name) {
                Some(path) => Project::open(&path),
                None => Err(e),
            },
        }
    }

    /// The open project or one in the folder, by the last part of a path that leads nowhere.
    fn nearby(&self, name: &str) -> Option<PathBuf> {
        let last = name.rsplit(['/', '\\']).next()?;
        let guest = self.guest.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let guest = guest.filter(|g| g.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(last)));
        // A project may have got a tidier name than the one that was asked for.
        guest.into_iter().chain([self.folder.join(last), self.folder.join(tidy(last))]).find(|p| p.is_file())
    }

    /// Opens a project to change. Only the agent's own may be.
    pub(crate) fn change(&self, name: &str) -> Result<Project, Error> {
        let project = self.look(name)?;
        let own = project.path().parent().is_some_and(|p| same_place(p, &self.folder));
        if own || self.is_guest(&project) {
            self.touch(project.path());
            Ok(project)
        } else { input(format!("only projects in {} can be changed; this one can only be read", self.folder.display())) }
    }

    /// Waits until no other long search is running.
    pub(crate) fn turn(&self) -> std::sync::MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Whether two paths lead to the same file or folder, which has to be there.
fn same_place(a: &Path, b: &Path) -> bool {
    // In a browser there are no links, and paths are always written the same way.
    if cfg!(target_family = "wasm") {
        return a == b;
    }
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// A name for a project out of whatever a model wrote.
pub(crate) fn tidy(name: &str) -> String {
    let name = name.replace('&', " and ").replace('+', " plus ");
    let good = |c: char| if c.is_alphanumeric() || "_-().,".contains(c) { c } else { ' ' };
    name.chars().map(good).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name for a file, without any folder.
pub(crate) fn plain_name(name: &str) -> Result<&str, Error> {
    let name = name.trim();
    let name = name.strip_suffix(".gpkg").unwrap_or(name);
    let good = |c: char| c.is_alphanumeric() || " _-().,".contains(c);
    let device = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str());
    if name.is_empty() || name.chars().count() > 80 || name.starts_with(['.', ' ']) || name.ends_with('.') || device || !name.chars().all(good) {
        return input("a name may have up to 80 letters, digits, spaces, and the signs _ - ( ) . ,");
    }
    Ok(name)
}

/// A number with six digits that count, which are enough to read and to compare.
pub(crate) fn short(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if v == v.round() && v.abs() < 1e15 {
        return (v as i64).into();
    }
    format!("{v:.5e}").parse::<f64>().map_or(Value::Null, Into::into)
}
