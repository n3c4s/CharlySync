//! Tauri commands exposed to the React UI.
//!
//! Each command is a thin wrapper that forwards to the `charly-core` engine and
//! maps core errors into strings the frontend can display.

use crate::{tray_labels, TrayHandles};
use charly_core::{
    ConflictEntry, DeviceInfo, Engine, FolderConfig, FolderStatus, GuestConfig, HostConfig,
    PeerConfig, ReconcileSummary, S3Config, S3Listing,
};
use tauri::State;

/// Convert any core error into a user-presentable string.
fn err_string(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// OS credential store service name for stored secrets (Windows Credential
/// Manager, macOS Keychain, etc. depending on the platform).
const KEYRING_SERVICE: &str = "SNEAKERNET_";

/// Service name used before the rebrand. Secrets saved under it are still
/// read so an upgraded install does not prompt for every password again;
/// anything written from now on lands under [`KEYRING_SERVICE`].
const LEGACY_KEYRING_SERVICE: &str = "Blackpixel Sync";

/// Read a secret, falling back to the pre-rebrand service name.
fn stored_password(key: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, key)
        .and_then(|e| e.get_password())
        .or_else(|_| {
            keyring::Entry::new(LEGACY_KEYRING_SERVICE, key).and_then(|e| e.get_password())
        })
        .ok()
}

/// The credential-store entry holding the E2E master passphrase.
pub fn e2e_entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, "e2e-master")
}

/// The stored E2E master passphrase, including one saved before the rebrand.
pub fn stored_e2e_master() -> Option<String> {
    stored_password("e2e-master")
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

/// One code carrying the cluster secret and this device's node id.
#[tauri::command]
pub fn invite_code(engine: State<'_, Engine>) -> Result<String, String> {
    engine.invite_code().map_err(err_string)
}

/// Accept an invite: join its cluster and pair with the issuing device.
#[tauri::command]
pub fn join_invite(engine: State<'_, Engine>, code: String) -> Result<DeviceInfo, String> {
    engine.join_invite(&code).map_err(err_string)?;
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
    engine
        .add_linked_folder(id, path, label)
        .map_err(err_string)
}

#[tauri::command]
pub fn remove_folder(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    engine.remove_folder(&id).map_err(err_string)
}

/// Set a folder's scan filters (developer .gitignore mode / disguise mode);
/// rescans in the background so the change applies right away.
#[tauri::command]
pub async fn set_folder_filters(
    engine: State<'_, Engine>,
    id: String,
    dev_mode: bool,
    disguise_mode: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine.set_folder_filters(&id, dev_mode, disguise_mode)
    })
    .await
    .map_err(err_string)?
    .map_err(err_string)
}

/// Set a folder's advanced rules: exclude globs, selected subfolders and
/// backup mode; rescans in the background.
#[tauri::command]
pub async fn set_folder_rules(
    engine: State<'_, Engine>,
    id: String,
    exclude: Vec<String>,
    include: Vec<String>,
    backup_mode: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine.set_folder_rules(&id, exclude, include, backup_mode)
    })
    .await
    .map_err(err_string)?
    .map_err(err_string)
}

/// Choose which storage connections a folder syncs against (null = all,
/// empty list = P2P/local only).
#[tauri::command]
pub fn set_folder_remotes(
    engine: State<'_, Engine>,
    id: String,
    remotes: Option<Vec<String>>,
) -> Result<(), String> {
    engine.set_folder_remotes(&id, remotes).map_err(err_string)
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

// ---- Guests ----------------------------------------------------------------

/// Mint an invite that opens only `folders` and never the whole workspace.
#[tauri::command]
pub fn create_guest_invite(
    engine: State<'_, Engine>,
    label: String,
    folders: Vec<String>,
    writable: bool,
) -> Result<String, String> {
    engine
        .create_guest_invite(label, folders, writable)
        .map_err(err_string)
}

/// Accept someone else's guest invite. Joins no cluster.
#[tauri::command]
pub fn join_guest_invite(engine: State<'_, Engine>, code: String) -> Result<String, String> {
    engine.join_guest_invite(&code).map_err(err_string)
}

#[tauri::command]
pub fn list_guests(engine: State<'_, Engine>) -> Vec<GuestConfig> {
    engine.guests()
}

#[tauri::command]
pub fn list_hosts(engine: State<'_, Engine>) -> Vec<HostConfig> {
    engine.hosts()
}

#[tauri::command]
pub fn revoke_guest(engine: State<'_, Engine>, token: String) -> Result<(), String> {
    engine.revoke_guest(&token).map_err(err_string)
}

#[tauri::command]
pub fn set_guest_folders(
    engine: State<'_, Engine>,
    token: String,
    folders: Vec<String>,
) -> Result<(), String> {
    engine
        .set_guest_folders(&token, folders)
        .map_err(err_string)
}

#[tauri::command]
pub fn leave_host(engine: State<'_, Engine>, node_id: String) -> Result<(), String> {
    engine.leave_host(&node_id).map_err(err_string)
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

/// The credential-store entry holding a connection's secret, by remote id.
pub fn remote_secret_entry(remote_id: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("remote:{remote_id}"))
}

/// Resolve the stored secret for a connection: the per-remote entry, the
/// legacy per-access-key entry, or empty for providers that don't need one.
pub fn stored_secret(remote: &charly_core::RemoteConfig) -> Result<String, String> {
    if let Some(secret) = stored_password(&format!("remote:{}", remote.id)) {
        return Ok(secret);
    }
    if let Some(secret) = stored_password(&format!("s3:{}", remote.storage.access_key_id)) {
        return Ok(secret);
    }
    if remote.storage.provider == "gcs" || remote.storage.provider == "webdav" {
        return Ok(String::new());
    }
    Err(format!(
        "No stored secret for connection '{}'; edit it and enter the secret again.",
        remote.name
    ))
}

/// Whether any storage connection is online.
#[tauri::command]
pub fn s3_status(engine: State<'_, Engine>) -> bool {
    engine.s3_running()
}

/// An `.unsupported` invitation: everything a non-technical user needs to add
/// a connection with one import. Carries the secret, so it is shared
/// privately — ideally a connection scoped (by bucket + prefix) to the one
/// folder being shared.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Invite {
    pub kind: String,
    pub version: u32,
    pub name: String,
    pub storage: S3Config,
    pub secret: String,
    #[serde(default)]
    pub interval_secs: u64,
}

/// Write an `.unsupported` invitation for one connection to `dest`.
#[tauri::command]
pub fn export_invite(
    engine: State<'_, Engine>,
    remote_id: String,
    dest: String,
) -> Result<(), String> {
    let remote = engine
        .remotes()
        .into_iter()
        .find(|r| r.id == remote_id)
        .ok_or_else(|| "unknown connection".to_string())?;
    let secret = stored_secret(&remote)?;
    let invite = Invite {
        kind: "unsupported-connection".into(),
        version: 1,
        name: remote.name,
        storage: remote.storage,
        secret,
        interval_secs: remote.interval_secs,
    };
    let body = serde_json::to_vec_pretty(&invite).map_err(err_string)?;
    std::fs::write(&dest, body).map_err(err_string)
}

/// Import an `.unsupported` invitation: add the connection and bring it online.
#[tauri::command]
pub async fn import_invite(engine: State<'_, Engine>, path: String) -> Result<String, String> {
    let raw = std::fs::read(&path).map_err(err_string)?;
    let invite: Invite = serde_json::from_slice(&raw)
        .map_err(|_| "That file is not a valid .unsupported invitation.".to_string())?;
    if invite.kind != "unsupported-connection" {
        return Err("That file is not an UNSUPPORTED_ connection invitation.".into());
    }

    let engine = engine.inner().clone();
    // Skip if an identical connection (same bucket + prefix) already exists.
    if let Some(existing) = engine.remotes().into_iter().find(|r| {
        r.storage.bucket == invite.storage.bucket
            && r.storage.prefix == invite.storage.prefix
            && r.storage.endpoint == invite.storage.endpoint
    }) {
        return Ok(existing.name);
    }

    let remote = engine
        .add_remote(invite.name.clone(), invite.storage, invite.interval_secs)
        .map_err(err_string)?;
    if !invite.secret.is_empty() {
        remote_secret_entry(&remote.id)
            .and_then(|e| e.set_password(&invite.secret))
            .map_err(err_string)?;
    }
    engine
        .connect_remote(&remote.id, &invite.secret)
        .await
        .map_err(err_string)?;
    Ok(remote.name)
}

/// Every configured connection plus its live status.
#[tauri::command]
pub fn list_remotes(engine: State<'_, Engine>) -> Vec<charly_core::RemoteStatus> {
    engine.remote_statuses()
}

/// Create a connection (secret goes to the OS credential store, never to
/// config) and bring it online.
#[tauri::command]
pub async fn add_remote(
    engine: State<'_, Engine>,
    name: String,
    mut config: S3Config,
    secret: String,
    interval_secs: u64,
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
    let secret = secret.trim().to_string();

    if secret.is_empty() && (config.provider == "s3" || config.provider == "azure") {
        return Err("Este proveedor necesita un secret. / This provider needs a secret.".into());
    }

    let remote = engine
        .add_remote(name, config, interval_secs)
        .map_err(err_string)?;
    if !secret.is_empty() {
        remote_secret_entry(&remote.id)
            .and_then(|e| e.set_password(&secret))
            .map_err(err_string)?;
    }
    engine
        .connect_remote(&remote.id, &secret)
        .await
        .map_err(err_string)
}

/// Bring an existing connection online using its stored secret.
#[tauri::command]
pub async fn connect_remote(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    let engine = engine.inner().clone();
    let remote = engine
        .remotes()
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| "unknown connection".to_string())?;
    let secret = stored_secret(&remote)?;
    engine
        .connect_remote(&id, &secret)
        .await
        .map_err(err_string)
}

/// Take a connection offline (keeps its configuration and secret).
#[tauri::command]
pub fn disconnect_remote(engine: State<'_, Engine>, id: String) {
    engine.disconnect_remote(&id);
}

/// Delete a connection and its stored secret.
#[tauri::command]
pub fn remove_remote(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    if let Ok(entry) = remote_secret_entry(&id) {
        let _ = entry.delete_credential();
    }
    engine.remove_remote(&id).map_err(err_string)
}

/// Change one connection's full-pass interval.
#[tauri::command]
pub fn set_remote_interval(engine: State<'_, Engine>, id: String, secs: u64) -> Result<(), String> {
    engine
        .set_remote_interval(&id, secs.clamp(30, 24 * 3600))
        .map_err(err_string)
}

/// Browse one directory level of the bucket's synced contents.
/// `path` is relative to the content root; empty string = top level.
#[tauri::command]
pub async fn s3_browse(
    engine: State<'_, Engine>,
    remote: Option<String>,
    path: String,
) -> Result<S3Listing, String> {
    let engine = engine.inner().clone();
    engine
        .s3_browse(remote.as_deref(), &path)
        .await
        .map_err(err_string)
}

/// Download a single bucket object (by full key) to a local file path.
#[tauri::command]
pub async fn s3_download(
    engine: State<'_, Engine>,
    remote: Option<String>,
    key: String,
    dest: String,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine
        .s3_download(remote.as_deref(), &key, dest.into())
        .await
        .map_err(err_string)
}

/// Upload local files into an explorer directory.
#[tauri::command]
pub async fn s3_upload(
    engine: State<'_, Engine>,
    remote: Option<String>,
    dest: String,
    sources: Vec<String>,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    let sources = sources.into_iter().map(Into::into).collect();
    engine
        .s3_upload_files(remote.as_deref(), &dest, sources)
        .await
        .map_err(err_string)
}

/// Delete a file or directory shown in the explorer.
#[tauri::command]
pub async fn s3_delete(
    engine: State<'_, Engine>,
    remote: Option<String>,
    path: String,
    is_dir: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine
        .s3_delete_entry(remote.as_deref(), &path, is_dir)
        .await
        .map_err(err_string)
}

/// Create the "SNEAKERNET_ Cloud" folder: Windows Explorer placeholders that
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

/// Workspace folders published by peers and storage connections that this
/// device has not configured yet (adoptable).
#[tauri::command]
pub async fn fetch_workspace(
    engine: State<'_, Engine>,
    remote: Option<String>,
) -> Result<Vec<charly_core::DiscoveredFolder>, String> {
    let engine = engine.inner().clone();
    engine
        .fetch_workspace(remote.as_deref())
        .await
        .map_err(err_string)
}

/// Adopt workspace folders on this device under `base_path`.
#[tauri::command]
pub async fn adopt_workspace(
    engine: State<'_, Engine>,
    remote: Option<String>,
    base_path: String,
    folder_ids: Vec<String>,
) -> Result<u32, String> {
    let engine = engine.inner().clone();
    engine
        .adopt_workspace(remote.as_deref(), base_path.into(), folder_ids)
        .await
        .map_err(err_string)
}

/// This machine's profile (permanent / temporary / show).
#[tauri::command]
pub fn get_machine_profile(engine: State<'_, Engine>) -> String {
    engine.machine_profile()
}

#[tauri::command]
pub fn set_machine_profile(engine: State<'_, Engine>, profile: String) -> Result<(), String> {
    engine.set_machine_profile(profile).map_err(err_string)
}

/// Leave this computer: final push, wipe local workspace copies (optional),
/// forget identity/config/caches, delete stored credentials, exit the app.
#[tauri::command]
pub async fn leave_computer(
    app: tauri::AppHandle,
    engine: State<'_, Engine>,
    delete_files: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();

    // Delete every stored secret for this machine, under both the current and
    // the pre-rebrand service name so nothing is left behind.
    let mut keys: Vec<String> = vec!["e2e-master".to_string()];
    for remote in engine.remotes() {
        keys.push(format!("remote:{}", remote.id));
        keys.push(format!("s3:{}", remote.storage.access_key_id));
    }
    for key in &keys {
        for service in [KEYRING_SERVICE, LEGACY_KEYRING_SERVICE] {
            if let Ok(entry) = keyring::Entry::new(service, key) {
                let _ = entry.delete_credential();
            }
        }
    }
    engine.set_e2e_master(None);

    engine
        .leave_computer(delete_files)
        .await
        .map_err(err_string)?;

    // A clean exit: relaunching starts from a blank state.
    app.exit(0);
    Ok(())
}

/// A workspace app plus whether it's installed on this machine
/// (None = can't tell, e.g. no package id for this OS).
#[derive(serde::Serialize)]
pub struct AppStatus {
    #[serde(flatten)]
    pub app: charly_core::WorkspaceApp,
    pub installed: Option<bool>,
}

/// The package id for this OS, if declared.
fn pkg_id(app: &charly_core::WorkspaceApp) -> Option<String> {
    #[cfg(windows)]
    let id = app.winget_id.trim();
    #[cfg(not(windows))]
    let id = app.brew_id.trim();
    (!id.is_empty()).then(|| id.to_string())
}

/// Run the OS package manager without flashing a console window.
fn pkg_command(args: &[&str]) -> std::process::Command {
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("winget");
    #[cfg(not(windows))]
    let mut cmd = std::process::Command::new("brew");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

fn app_installed(id: &str) -> Option<bool> {
    #[cfg(windows)]
    let out = pkg_command(&["list", "--id", id, "--exact", "--disable-interactivity"]).output();
    #[cfg(not(windows))]
    let out = pkg_command(&["list", id]).output();
    out.ok().map(|o| o.status.success())
}

/// Programs installed on THIS machine that the package manager knows,
/// ready to add to the workspace without typing any id.
#[tauri::command]
pub async fn detect_installed_apps() -> Result<Vec<charly_core::WorkspaceApp>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(windows)]
        {
            // `winget export` emits JSON with the package identifiers of
            // everything correlated to a winget source. It exits non-zero
            // when some installed programs have no package — the file is
            // still written, so ignore the status.
            let tmp = std::env::temp_dir().join("sneakernet-winget-export.json");
            let _ = pkg_command(&[
                "export",
                "-o",
                &tmp.to_string_lossy(),
                "--accept-source-agreements",
                "--disable-interactivity",
            ])
            .output();
            let raw = std::fs::read_to_string(&tmp).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&tmp);
            let doc: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            if let Some(sources) = doc["Sources"].as_array() {
                for src in sources {
                    if let Some(packages) = src["Packages"].as_array() {
                        for p in packages {
                            if let Some(id) = p["PackageIdentifier"].as_str() {
                                out.push(charly_core::WorkspaceApp {
                                    name: id.rsplit('.').next().unwrap_or(id).to_string(),
                                    winget_id: id.to_string(),
                                    brew_id: String::new(),
                                });
                            }
                        }
                    }
                }
            }
            out.sort_by(|a: &charly_core::WorkspaceApp, b| a.name.cmp(&b.name));
            Ok(out)
        }
        #[cfg(not(windows))]
        {
            let out = pkg_command(&["list", "--cask", "-1"])
                .output()
                .map_err(|e| e.to_string())?;
            let list = String::from_utf8_lossy(&out.stdout);
            Ok(list
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| charly_core::WorkspaceApp {
                    name: l.trim().to_string(),
                    winget_id: String::new(),
                    brew_id: l.trim().to_string(),
                })
                .collect())
        }
    })
    .await
    .map_err(err_string)?
}

/// The workspace app list plus per-app installed status.
#[tauri::command]
pub async fn list_apps(engine: State<'_, Engine>) -> Result<Vec<AppStatus>, String> {
    let apps = engine.workspace_apps();
    tauri::async_runtime::spawn_blocking(move || {
        apps.into_iter()
            .map(|app| {
                let installed = pkg_id(&app).and_then(|id| app_installed(&id));
                AppStatus { app, installed }
            })
            .collect()
    })
    .await
    .map_err(err_string)
}

/// Install one workspace app through winget/brew (silent). Slow: minutes.
#[tauri::command]
pub async fn install_app(engine: State<'_, Engine>, name: String) -> Result<(), String> {
    let engine = engine.inner().clone();
    let app = engine
        .workspace_apps()
        .into_iter()
        .find(|a| a.name == name)
        .ok_or_else(|| "unknown app".to_string())?;
    let id = pkg_id(&app).ok_or_else(|| {
        "Esta app no tiene id para este sistema. / No package id for this OS.".to_string()
    })?;

    engine.emit(charly_core::EngineEvent::Log {
        level: "info".into(),
        message: format!("Installing '{}' ({id})…", app.name),
    });
    let result = tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        let out = pkg_command(&[
            "install",
            "--id",
            &id,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
        .output();
        #[cfg(not(windows))]
        let out = pkg_command(&["install", &id]).output();
        out
    })
    .await
    .map_err(err_string)?
    .map_err(err_string)?;

    if result.status.success() {
        engine.emit(charly_core::EngineEvent::Log {
            level: "info".into(),
            message: format!("'{}' installed", app.name),
        });
        Ok(())
    } else {
        let detail = String::from_utf8_lossy(&result.stdout);
        let msg = format!(
            "install of '{}' failed: {}",
            app.name,
            detail.lines().last().unwrap_or("unknown error")
        );
        engine.emit(charly_core::EngineEvent::Log {
            level: "error".into(),
            message: msg.clone(),
        });
        Err(msg)
    }
}

/// Replace the workspace app list.
#[tauri::command]
pub fn set_workspace_apps(
    engine: State<'_, Engine>,
    apps: Vec<charly_core::WorkspaceApp>,
) -> Result<(), String> {
    engine.set_workspace_apps(apps).map_err(err_string)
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
    engine
        .set_folder_encrypted(&id, encrypted)
        .map_err(err_string)
}

/// Stored versions of a file (newest first).
#[tauri::command]
pub async fn s3_list_versions(
    engine: State<'_, Engine>,
    remote: Option<String>,
    path: String,
) -> Result<Vec<charly_core::S3File>, String> {
    let engine = engine.inner().clone();
    engine
        .s3_list_versions(remote.as_deref(), &path)
        .await
        .map_err(err_string)
}

/// Deleted files (restorable from history) in an explorer directory.
#[tauri::command]
pub async fn s3_list_trash(
    engine: State<'_, Engine>,
    remote: Option<String>,
    dir: String,
) -> Result<Vec<charly_core::S3File>, String> {
    let engine = engine.inner().clone();
    engine
        .s3_list_trash(remote.as_deref(), &dir)
        .await
        .map_err(err_string)
}

/// Restore a stored version over the live object.
#[tauri::command]
pub async fn s3_restore(
    engine: State<'_, Engine>,
    remote: Option<String>,
    path: String,
    version_key: String,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine
        .s3_restore(remote.as_deref(), &path, &version_key)
        .await
        .map_err(err_string)
}

/// Rename a file or directory shown in the explorer.
#[tauri::command]
pub async fn s3_rename(
    engine: State<'_, Engine>,
    remote: Option<String>,
    path: String,
    new_name: String,
    is_dir: bool,
) -> Result<(), String> {
    let engine = engine.inner().clone();
    engine
        .s3_rename_entry(remote.as_deref(), &path, &new_name, is_dir)
        .await
        .map_err(err_string)
}

#[tauri::command]
pub fn list_conflicts(
    engine: State<'_, Engine>,
    folder_id: String,
) -> Result<Vec<ConflictEntry>, String> {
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

/// Whether SNEAKERNET_ is registered to launch automatically on sign-in.
#[tauri::command]
pub fn autostart_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(err_string)
}

/// Enable or disable launching SNEAKERNET_ automatically on sign-in.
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
