mod commands;
mod state;

use state::AppState;
use tauri::Manager;

/// Puts the blurred desktop behind the transparent webview: vibrancy on macOS, Mica on
/// Windows 11 (Acrylic where Mica isn't available). Failure only costs the look, so it's logged.
fn apply_glass(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{NSVisualEffectMaterial, NSVisualEffectState, apply_vibrancy};
        // UnderWindowBackground follows the system light/dark appearance (HudWindow stays dark).
        if let Err(e) = apply_vibrancy(
            window,
            NSVisualEffectMaterial::UnderWindowBackground,
            Some(NSVisualEffectState::FollowsWindowActiveState),
            Some(12.0),
        ) {
            eprintln!("squeeze: vibrancy unavailable: {e}");
        }
    }
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::{apply_acrylic, apply_mica};
        if let Err(e) = apply_mica(window, None) {
            eprintln!("squeeze: mica unavailable ({e}), trying acrylic");
            if let Err(e) = apply_acrylic(window, None) {
                eprintln!("squeeze: acrylic unavailable: {e}");
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = window;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let started = std::time::Instant::now();
    // Release bundles: Tauri puts sidecars next to the main executable (triple suffix stripped).
    // Debug builds skip this: tauri-build copies possibly stale sidecars into target/debug, so dev
    // uses SQUEEZE_FFMPEG_DIR / PATH / Homebrew instead.
    #[cfg(not(debug_assertions))]
    let sidecar_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    #[cfg(debug_assertions)]
    let sidecar_dir: Option<std::path::PathBuf> = None;
    let tools = engine::runner::Tools::discover(sidecar_dir.as_deref());
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .manage(AppState::new(tools))
        .setup(move |app| {
            if std::env::var_os("SQUEEZE_TIMING").is_some() {
                eprintln!("squeeze: setup reached {} ms after run()", started.elapsed().as_millis());
            }
            if let Some(window) = app.get_webview_window("main") {
                apply_glass(&window);
            }
            Ok(())
        })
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
