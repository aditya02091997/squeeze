mod commands;
mod state;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Homebrew/PATH ffmpeg for now; the bundled sidecar comes later.
    let tools = engine::runner::Tools::discover(None);
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .manage(AppState::new(tools))
        .invoke_handler(tauri::generate_handler![
            commands::init,
            commands::add_paths,
            commands::remove_file,
            commands::clear_files,
            commands::options,
            commands::target_option,
            commands::refine,
            commands::suggested_name,
            commands::export,
            commands::cancel_export,
            commands::set_background,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
