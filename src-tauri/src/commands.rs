//! Tauri commands exposed to the React UI.
//!
//! Each command is a thin wrapper that forwards to the `charly-core` engine and
//! maps core errors into strings the frontend can display.

use crate::{tray_labels, TrayHandles};
use charly_core::{
    ConflictEntry, DeviceInfo, Engine, FolderConfig, FolderStatus, PeerConfig, ReconcileSummary,
    S3Config, S3Listing,
};
use tauri::State;

/// Convert any core error into a user-presentable string.
fn err_string(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// OS credential store service name for stored secrets (Windows Credential
/// Manager, macOS Keychain, etc. depending on the platform).
const KEYRING_SERVICE: &str = "Blackpixel Sync";

/// The credential-store entry holding the S3 secret access key for `key_id`.
pub fn s3_secret_entry(key_id: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("s3:{key_id}"))
}

/// The credential-store entry holding the E2E master passphrase.
pub fn e2e_entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, "e2e-master")
}

#[tauri::command]
pub fn core_version() -> String {
    charly_core::core_version().to_string()
}

#[tauri::command]
pub fn device_info(engine: State<'_, Engine>) -> DeviceInfo {
    engine.device_info()
}

#[tauri::command]
pub fn set_device_name(engine: State<'_, Engine>, name: String) -> Result<DeviceInfo, String> {
    engine.set_device_name(name).map_err(err_string)?;
    Ok(engine.device_info())
}

#[tauri::command]
pub fn create_cluster(engine: State<'_, Engine>) -> Result<String, String> {
    engine.create_cluster().map_err(err_string)
}

#[tauri::command]
pub fn join_cluster(engine: State<'_, Engine>, code: String) -> Result<DeviceInfo, String> {
    engine.join_cluster(&code).map_err(err_string)?;
    Ok(engine.device_info())
}

#[tauri::command]
pub fn list_folders(engine: State<'_, Engine>) -> Vec<FolderConfig> {
    engine.folders()
}

#[tauri::command]
pub fn folder_statuses(engine: State<'_, Engine>) -> Result<Vec<FolderStatus>, String> {
    engine.folder_statuses().map_err(err_string)
}

#[tauri::command]
pub fn add_folder(
    engine: State<'_, Engine>,
    path: String,
    label: String,
) -> Result<FolderConfig, String> {
    engine.add_folder_path(path, label).map_err(err_string)
}

#[tauri::command]
pub fn add_linked_folder(
    engine: State<'_, Engine>,
    id: String,
    path: String,
    label: String,
) -> Result<FolderConfig, String> {
    engine.add_linked_folder(id, path, label).map_err(err_string)
}

#[tauri::command]
pub fn remove_folder(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    engine.remove_folder(&id).map_err(err_string)
}

/// Pause or resume synchronization for a single folder.
#[tauri::command]
pub fn set_folder_enabled(
    engine: State<'_, Engine>,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    engine.set_folder_enabled(&id, enabled).map_err(err_string)
}

#[tauri::command]
pub fn scan_folder(engine: State<'_, Engine>, id: String) -> Result<ReconcileSummary, String> {
    engine.reconcile_folder(&id).map_err(err_string)
}

#[tauri::command]
pub fn scan_all(engine: State<'_, Engine>) -> Result<(), String> {
    engine.scan_all().map_err(err_string)
}

#[tauri::command]
pub fn list_peers(engine: State<'_, Engine>) -> Vec<PeerConfig> {
    engine.peers()
}

#[tauri::command]
pub fn add_peer(engine: State<'_, Engine>, node_id: String, label: String) -> Result<(), String> {
    engine.add_peer(node_id, label).map_err(err_string)
}

#[tauri::command]
pub fn remove_peer(engine: State<'_, Engine>, node_id: String) -> Result<(), String> {
    engine.remove_peer(&node_id).map_err(err_string)
}

/// Whether the P2P node is currently online.
#[tauri::command]
pub fn p2p_status(engine: State<'_, Engine>) -> bool {
    engine.p2p_running()
}

/// Trigger an immediate synchronization pass with all peers.
#[tauri::command]
pub async fn sync_now(engine: State<'_, Engine>) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine.sync_once().await.map_err(err_string)
}

#[tauri::command]
pub fn get_s3_config(engine: State<'_, Engine>) -> Option<S3Config> {
    engine.s3_config()
}

#[tauri::command]
pub fn s3_status(engine: State<'_, Engine>) -> bool {
    engine.s3_running()
}

/// Store the S3 configuration plus secret (secret goes to the OS credential
/// store, never to the config file), then bring the S3 relay online.
///
/// An empty secret field means "keep the one already stored for this key" —
/// it must never overwrite a saved secret with an empty string.
#[tauri::command]
pub async fn set_s3_config(
    engine: State<'_, Engine>,
    mut config: S3Config,
    secret_access_key: String,
) -> Result<(), String> {
    let engine = engine.inner().clone();

    // Credentials are routinely copy-pasted; stray whitespace breaks signing.
    config.bucket = config.bucket.trim().to_string();
    config.region = config.region.trim().to_string();
    config.prefix = config.prefix.trim().to_string();
    config.access_key_id = config.access_key_id.trim().to_string();
    config.endpoint = config
        .endpoint
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty());
    let secret_access_key = secret_access_key.trim().to_string();

    let entry = s3_secret_entry(&config.access_key_id).map_err(err_string)?;
    let secret = if secret_access_key.is_empty() {
        // Google Cloud authenticates via the service-account file, not a
        // stored secret; every other provider needs one.
        match entry.get_password() {
            Ok(stored) => stored,
            Err(_) if config.provider == "gcs" => String::new(),
            Err(_) => {
                return Err(
                    "No hay un Secret guardado para esta credencial; introdúcelo. / \
                     No stored secret for this credential; please enter it."
                        .to_string(),
                )
            }
        }
    } else {
        entry.set_password(&secret_access_key).map_err(err_string)?;
        secret_access_key
    };

    engine.set_s3_config(Some(config)).map_err(err_string)?;
    engine.configure_s3(&secret).await.map_err(err_string)
}

/// Deactivate the S3 relay (keeps the saved configuration).
#[tauri::command]
pub fn disable_s3(engine: State<'_, Engine>) {
    engine.disable_s3();
}

/// Browse one directory level of the bucket's synced contents.
/// `path` is relative to the content root; empty string = top level.
#[tauri::command]
pub async fn s3_browse(engine: State<'_, Engine>, path: String) -> Result<S3Listing, String> {
    let engine = engine.inner().clone();
    engine.s3_browse(&path).await.map_err(err_string)
}

/// Download a single bucket object (by full key) to a local file path.
#[tauri::command]
pub async fn s3_download(
    engine: State<'_, Engine>,
    key: String,
    dest: String,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine.s3_download(&key, dest.into()).await.map_err(err_string)
}

/// Upload local files into an explorer directory.
#[tauri::command]
pub async fn s3_upload(
    engine: State<'_, Engine>,
    dest: String,
    sources: Vec<String>,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    let sources = sources.into_iter().map(Into::into).collect();
    engine.s3_upload_files(&dest, sources).await.map_err(err_string)
}

/// Delete a file or directory shown in the explorer.
#[tauri::command]
pub async fn s3_delete(
    engine: State<'_, Engine>,
    path: String,
    is_dir: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine.s3_delete_entry(&path, is_dir).await.map_err(err_string)
}

/// Create the "Blackpixel Cloud" folder: Windows Explorer placeholders that
/// mirror the whole bucket and download when opened.
#[tauri::command]
pub async fn create_cloud_folder(
    engine: State<'_, Engine>,
    local_path: String,
) -> Result<FolderConfig, String> {
    #[cfg(windows)]
    {
        let engine = engine.inner().clone();
        engine
            .create_cloud_folder(local_path.into())
            .await
            .map_err(err_string)
    }
    #[cfg(not(windows))]
    {
        let _ = (engine, local_path);
        Err("files on demand are only available on Windows".into())
    }
}

/// Dehydrate an on-demand folder's hydrated files ("free up space").
#[tauri::command]
pub async fn free_space(engine: State<'_, Engine>, id: String) -> Result<u64, String> {
    #[cfg(windows)]
    {
        let engine = engine.inner().clone();
        tauri::async_runtime::spawn_blocking(move || engine.free_space_folder(&id))
            .await
            .map_err(err_string)?
            .map_err(err_string)
    }
    #[cfg(not(windows))]
    {
        let _ = (engine, id);
        Err("files on demand are only available on Windows".into())
    }
}

/// Seconds between full sync passes.
#[tauri::command]
pub fn get_sync_interval(engine: State<'_, Engine>) -> u64 {
    engine.sync_interval()
}

/// Set the full-pass interval (cost control against paid providers).
#[tauri::command]
pub fn set_sync_interval(engine: State<'_, Engine>, secs: u64) -> Result<(), String> {
    engine.set_sync_interval(secs.clamp(30, 24 * 3600)).map_err(err_string)
}

/// Whether an E2E master key is currently loaded.
#[tauri::command]
pub fn e2e_status(engine: State<'_, Engine>) -> bool {
    engine.e2e_configured()
}

/// Set (or clear, with an empty string) the E2E master passphrase. It lives
/// in the OS credential store and in engine memory, never in config files.
#[tauri::command]
pub fn set_e2e_key(engine: State<'_, Engine>, passphrase: String) -> Result<(), String> {
    let passphrase = passphrase.trim().to_string();
    let entry = e2e_entry().map_err(err_string)?;
    if passphrase.is_empty() {
        let _ = entry.delete_credential();
        engine.set_e2e_master(None);
    } else {
        entry.set_password(&passphrase).map_err(err_string)?;
        engine.set_e2e_master(Some(passphrase));
    }
    Ok(())
}

/// Toggle end-to-end encryption for one folder.
#[tauri::command]
pub fn set_folder_encrypted(
    engine: State<'_, Engine>,
    id: String,
    encrypted: bool,
) -> Result<(), String> {
    engine.set_folder_encrypted(&id, encrypted).map_err(err_string)
}

/// Stored versions of a file (newest first).
#[tauri::command]
pub async fn s3_list_versions(
    engine: State<'_, Engine>,
    path: String,
) -> Result<Vec<charly_core::S3File>, String> {
    let engine = engine.inner().clone();
    engine.s3_list_versions(&path).await.map_err(err_string)
}

/// Deleted files (restorable from history) in an explorer directory.
#[tauri::command]
pub async fn s3_list_trash(
    engine: State<'_, Engine>,
    dir: String,
) -> Result<Vec<charly_core::S3File>, String> {
    let engine = engine.inner().clone();
    engine.s3_list_trash(&dir).await.map_err(err_string)
}

/// Restore a stored version over the live object.
#[tauri::command]
pub async fn s3_restore(
    engine: State<'_, Engine>,
    path: String,
    version_key: String,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine.s3_restore(&path, &version_key).await.map_err(err_string)
}

/// Rename a file or directory shown in the explorer.
#[tauri::command]
pub async fn s3_rename(
    engine: State<'_, Engine>,
    path: String,
    new_name: String,
    is_dir: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine
        .s3_rename_entry(&path, &new_name, is_dir)
        .await
        .map_err(err_string)
}

#[tauri::command]
pub fn list_conflicts(engine: State<'_, Engine>, folder_id: String) -> Result<Vec<ConflictEntry>, String> {
    engine.list_conflicts(&folder_id).map_err(err_string)
}

#[tauri::command]
pub fn resolve_conflict(
    engine: State<'_, Engine>,
    folder_id: String,
    conflict_rel: String,
    keep_conflict: bool,
) -> Result<(), String> {
    engine
        .resolve_conflict(&folder_id, &conflict_rel, keep_conflict)
        .map_err(err_string)
}

/// Whether Blackpixel Sync is registered to launch automatically on sign-in.
#[tauri::command]
pub fn autostart_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(err_string)
}

/// Enable or disable launching Blackpixel Sync automatically on sign-in.
#[tauri::command]
pub fn set_autostart(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    if enabled {
        manager.enable().map_err(err_string)
    } else {
        manager.disable().map_err(err_string)
    }
}

/// Update the tray menu's language to match the UI's resolved locale. Called
/// by the frontend once i18next has determined the active language and on
/// every manual language switch.
#[tauri::command]
pub fn set_ui_language(tray: State<'_, TrayHandles>, lang: String) -> Result<(), String> {
    let (show, sync, quit) = tray_labels(&lang);
    tray.show.set_text(show).map_err(err_string)?;
    tray.sync.set_text(sync).map_err(err_string)?;
    tray.quit.set_text(quit).map_err(err_string)?;
    Ok(())
}
