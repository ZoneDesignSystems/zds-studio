//! What only the desktop can do, and the way to everything else.

use tauri::{AppHandle, Manager, State, ipc::Response, path::BaseDirectory};
use tauri_plugin_opener::OpenerExt;
use zds_commands::{App, call};

/// Runs a command of the engine off the main thread, so that the window stays
/// responsive.
#[tauri::command(async)]
pub fn engine(app: State<App>, name: String, arguments: serde_json::Value) -> Result<Response, String> {
    call(&app, &name, arguments).map(Response::new)
}

/// Steps finished, and expected so far.
#[tauri::command]
pub fn progress(app: State<App>) -> (usize, usize) {
    app.progress()
}

#[tauri::command]
pub fn cancel(app: State<App>) {
    app.cancel();
}

/// Opens the user manual in the program that the computer uses for PDF files.
#[tauri::command(async)]
pub fn open_manual(handle: AppHandle) -> Result<(), String> {
    let path = handle.path().resolve("ZDS_Studio_User_Manual.pdf", BaseDirectory::Resource).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err(format!("The user manual is missing: {}", path.display()));
    }
    // Without the prefix for long paths, which some programs cannot read.
    let path = path.to_string_lossy();
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    handle.opener().open_path(path, None::<&str>).map_err(|e| format!("The user manual could not be opened ({e}). It is here: {path}"))
}
