#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assistant;
mod commands;

use tauri::Manager;

fn main() {
    // Started with `mcp` by an AI program, it offers its tools and opens no window.
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == "mcp") {
        let folder = match (arguments.next(), arguments.next()) {
            (Some(option), Some(folder)) if option == "--folder" => Some(folder.into()),
            (None, _) => zds_agent::Workshop::usual_folder(),
            _ => None,
        };
        let served = match folder {
            Some(folder) => zds_agent::mcp::serve(folder).map_err(|e| e.to_string()),
            None => Err("use: mcp [--folder FOLDER]".into()),
        };
        if let Err(message) = served {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let demos = app.path().resolve("demo", tauri::path::BaseDirectory::Resource)?;
            app.manage(zds_commands::App::new(demos));
            Ok(())
        })
        .manage(assistant::Assistant::default())
        .invoke_handler(tauri::generate_handler![
            commands::engine,
            commands::progress,
            commands::cancel,
            commands::open_manual,
            assistant::assistant_settings,
            assistant::assistant_has_key,
            assistant::assistant_models,
            assistant::test_assistant,
            assistant::save_assistant,
            assistant::assistant_jobs,
            assistant::chat_send,
            assistant::chat_decide,
            assistant::chat_stop,
            assistant::chat_new,
            assistant::open_source,
            assistant::census_categories,
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
