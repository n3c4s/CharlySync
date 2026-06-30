//! Blackpixel Sync Tauri backend.
//!
//! This thin layer exposes the pure `charly-core` engine to the React UI via
//! Tauri commands and events. Business logic lives in `charly-core`.

mod commands;

use charly_core::Engine;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};
use tauri_plugin_autostart::MacosLauncher;

/// Name of the window event channel carrying `EngineEvent`s to the UI.
const ENGINE_EVENT: &str = "engine-event";

/// Reveal and focus the main window (used by the tray icon/menu).
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Build the system-tray icon with a context menu. Closing the window hides it
/// to the tray so background synchronization keeps running.
fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Abrir Blackpixel Sync", true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", "Sincronizar ahora", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &sync, &quit])?;

    TrayIconBuilder::with_id("main-tray")
        .icon(app.default_window_icon().cloned().expect("window icon"))
        .tooltip("Blackpixel Sync")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "sync" => {
                if let Some(engine) = app.try_state::<Engine>() {
                    let engine = engine.inner().clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = engine.sync_once().await;
                    });
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,charlysync=debug,charly_core=debug".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(|app| {
            setup_tray(app.handle())?;
            // Anchor all persistent state under the platform app-data dir,
            // e.g. %APPDATA%/one.blackpixel.sync on Windows.
            let data_dir = app.path().app_data_dir()?;
            let engine = Engine::load(data_dir)?;
            tracing::info!(node_id = %engine.device_info().node_id, "engine initialized");

            // Forward engine events to the webview.
            let app_handle = app.handle().clone();
            let mut rx = engine.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            let _ = app_handle.emit(ENGINE_EVENT, event);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });

            // Run the initial scan + start watchers off the UI thread.
            let startup_engine = engine.clone();
            std::thread::spawn(move || {
                if let Err(e) = startup_engine.start() {
                    tracing::error!("engine startup failed: {e}");
                }
            });

            // Bring the P2P node online within the Tokio runtime.
            let p2p_engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = p2p_engine.start_p2p().await {
                    tracing::error!("p2p startup failed: {e}");
                    return;
                }
                // Bring the S3 relay online if it was configured previously.
                if let Some(cfg) = p2p_engine.s3_config() {
                    if let Ok(entry) = commands::s3_secret_entry(&cfg.access_key_id) {
                        if let Ok(secret) = entry.get_password() {
                            if let Err(e) = p2p_engine.configure_s3(&secret).await {
                                tracing::warn!("s3 auto-configure failed: {e}");
                            }
                        }
                    }
                }

                // Begin periodic pull-based synchronization with peers.
                p2p_engine.start_sync_loop(15);
            });

            app.manage(engine);
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window only hides it; the engine keeps syncing in the
            // background. Use the tray's "Salir" to fully quit.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::core_version,
            commands::device_info,
            commands::set_device_name,
            commands::create_cluster,
            commands::join_cluster,
            commands::list_folders,
            commands::folder_statuses,
            commands::add_folder,
            commands::add_linked_folder,
            commands::remove_folder,
            commands::scan_folder,
            commands::scan_all,
            commands::list_peers,
            commands::add_peer,
            commands::remove_peer,
            commands::p2p_status,
            commands::sync_now,
            commands::get_s3_config,
            commands::s3_status,
            commands::set_s3_config,
            commands::disable_s3,
            commands::list_conflicts,
            commands::resolve_conflict,
            commands::autostart_enabled,
            commands::set_autostart,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
