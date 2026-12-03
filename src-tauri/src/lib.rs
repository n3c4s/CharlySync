//! SNEAKERNET_ Tauri backend.
//!
//! This thin layer exposes the pure `charly-core` engine to the React UI via
//! Tauri commands and events. Business logic lives in `charly-core`.

mod commands;
mod disk_clone;

use charly_core::Engine;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};
use tauri_plugin_autostart::MacosLauncher;

/// Name of the window event channel carrying `EngineEvent`s to the UI.
const ENGINE_EVENT: &str = "engine-event";

/// Live handles to the tray menu items, kept around so their text can be
/// updated when the UI language changes (native menus aren't aware of i18next).
pub(crate) struct TrayHandles {
    pub show: MenuItem<tauri::Wry>,
    pub sync: MenuItem<tauri::Wry>,
    pub quit: MenuItem<tauri::Wry>,
}

/// Tray menu labels for a given language code (anything starting with "en"
/// is treated as English; everything else defaults to Spanish).
pub(crate) fn tray_labels(lang: &str) -> (&'static str, &'static str, &'static str) {
    if lang.starts_with("en") {
        ("Open SNEAKERNET_", "Sync now", "Quit")
    } else {
        ("Abrir SNEAKERNET_", "Sincronizar ahora", "Salir")
    }
}

/// Best-effort detection of the OS UI language, used only to pick the
/// tray's initial text before the frontend reports its resolved i18n locale.
fn detect_system_lang() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "es".to_string())
}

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
fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<TrayHandles> {
    let (show_label, sync_label, quit_label) = tray_labels(&detect_system_lang());
    let show = MenuItem::with_id(app, "show", show_label, true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", sync_label, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &sync, &quit])?;

    TrayIconBuilder::with_id("main-tray")
        .icon(app.default_window_icon().cloned().expect("window icon"))
        .tooltip("SNEAKERNET_")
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
    Ok(TrayHandles { show, sync, quit })
}

/// Carry an existing install over from the pre-rebrand bundle identifier.
///
/// The data directory is derived from the identifier, so renaming the app
/// would otherwise strand the device keypair, the cluster secret and every
/// configured folder, and the machine would rejoin the cluster as a stranger.
/// The old directory is left untouched as a fallback.
fn adopt_legacy_data_dir(data_dir: &std::path::Path) {
    if data_dir.join("identity.json").exists() {
        return;
    }
    let Some(legacy) = data_dir
        .parent()
        .map(|p| p.join("one.blackpixel.sync"))
        .filter(|p| p.join("identity.json").exists())
    else {
        return;
    };

    if let Err(e) = std::fs::create_dir_all(data_dir) {
        eprintln!("could not create data dir: {e}");
        return;
    }
    // Only the state that defines this device; caches and logs regenerate.
    for name in ["identity.json", "config.json", "index.sqlite"] {
        let (from, to) = (legacy.join(name), data_dir.join(name));
        if from.exists() && !to.exists() {
            if let Err(e) = std::fs::copy(&from, &to) {
                eprintln!("could not carry over {name}: {e}");
            }
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_notification::init())
        // The updater needs the process plugin to relaunch after installing.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let tray = setup_tray(app.handle())?;
            app.manage(tray);
            app.manage(disk_clone::SharedCloneState::default());
            // Anchor all persistent state under the platform app-data dir,
            // e.g. %APPDATA%/one.unsupported.sneakernet on Windows or
            // ~/Library/Application Support/one.unsupported.sneakernet on macOS.
            let data_dir = app.path().app_data_dir()?;
            adopt_legacy_data_dir(&data_dir);

            // Engine logs go to a daily-rolling file so problems in the
            // installed app (which has no console) stay diagnosable.
            let log_dir = data_dir.join("logs");
            std::fs::create_dir_all(&log_dir)?;
            let (log_writer, log_guard) = tracing_appender::non_blocking(
                tracing_appender::rolling::daily(&log_dir, "sneakernet.log"),
            );
            app.manage(log_guard);
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                        // iroh's network probes are extremely chatty; keep the
                        // log readable for actual sync diagnostics.
                        "info,charlysync=debug,charly_core=debug,iroh=error,netwatch=error,\
                         portmapper=error,hickory_resolver=off"
                            .into()
                    }),
                )
                .with_writer(log_writer)
                .with_ansi(false)
                .init();

            let engine = Engine::load(data_dir)?;
            tracing::info!(node_id = %engine.device_info().node_id, "engine initialized");

            // Load the E2E master passphrase from the credential store, if set.
            {
                if let Some(passphrase) = commands::stored_e2e_master() {
                    engine.set_e2e_master(Some(passphrase));
                }
            }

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
                // Bring every configured storage connection online — in
                // parallel, so one unreachable endpoint can't delay the rest
                // or the sync loop.
                for remote in p2p_engine.remotes() {
                    let engine = p2p_engine.clone();
                    tauri::async_runtime::spawn(async move {
                        match commands::stored_secret(&remote) {
                            Ok(secret) => {
                                if let Err(e) = engine.connect_remote(&remote.id, &secret).await {
                                    tracing::warn!("connection '{}' failed: {e}", remote.name);
                                    engine.emit(charly_core::EngineEvent::Log {
                                        level: "error".into(),
                                        message: format!(
                                            "Connection '{}' failed: {e}",
                                            remote.name
                                        ),
                                    });
                                }
                            }
                            Err(e) => tracing::warn!("{e}"),
                        }
                    });
                }

                // Begin periodic synchronization. Local changes trigger a
                // pass within ~2s via the dirty flag; each connection polls
                // on its own interval (cost control).
                p2p_engine.start_sync_loop();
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
            commands::invite_code,
            commands::join_invite,
            commands::list_folders,
            commands::folder_statuses,
            commands::add_folder,
            commands::add_linked_folder,
            commands::remove_folder,
            commands::set_folder_enabled,
            commands::set_folder_remotes,
            commands::set_folder_filters,
            commands::set_folder_rules,
            commands::scan_folder,
            commands::scan_all,
            commands::list_peers,
            commands::add_peer,
            commands::remove_peer,
            commands::create_guest_invite,
            commands::join_guest_invite,
            commands::list_guests,
            commands::list_hosts,
            commands::revoke_guest,
            commands::set_guest_folders,
            commands::leave_host,
            commands::p2p_status,
            commands::sync_now,
            commands::s3_status,
            commands::list_remotes,
            commands::export_invite,
            commands::import_invite,
            commands::add_remote,
            commands::connect_remote,
            commands::disconnect_remote,
            commands::remove_remote,
            commands::set_remote_interval,
            commands::s3_browse,
            commands::s3_download,
            commands::s3_upload,
            commands::s3_delete,
            commands::s3_rename,
            commands::s3_list_versions,
            commands::s3_list_trash,
            commands::s3_restore,
            commands::create_cloud_folder,
            commands::fetch_workspace,
            commands::adopt_workspace,
            commands::get_machine_profile,
            commands::set_machine_profile,
            commands::leave_computer,
            commands::list_apps,
            commands::detect_installed_apps,
            commands::install_app,
            commands::set_workspace_apps,
            commands::free_space,
            commands::e2e_status,
            commands::set_e2e_key,
            commands::set_folder_encrypted,
            commands::list_conflicts,
            commands::resolve_conflict,
            commands::autostart_enabled,
            commands::set_autostart,
            commands::set_ui_language,
            disk_clone::list_drives,
            disk_clone::list_physical_disks,
            disk_clone::start_disk_clone,
            disk_clone::cancel_disk_clone,
            disk_clone::clone_progress,
            disk_clone::create_system_image,
            disk_clone::extend_partition,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
