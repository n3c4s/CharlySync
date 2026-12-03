//! The runtime engine: the single handle the application drives.
//!
//! The engine owns the device identity, persisted configuration, the SQLite
//! file index, the filesystem watchers, and an event bus the UI subscribes to.
//! Later steps grow it with the P2P/S3 transports behind this same handle.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use futures::stream::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::config::{
    AppConfig, AppPaths, FolderConfig, GuestConfig, HostConfig, PeerConfig, RemoteConfig, S3Config,
};
use crate::error::{CoreError, Result};
use crate::identity::DeviceIdentity;
use crate::index::{resolve_path, FolderStats, IndexDb, IndexedFile, ReconcileSummary};
use crate::sync_engine::{decide, SyncDecision};
use crate::transport_p2p::{P2pHandler, P2pNode, PeerConnection};
use crate::transport_s3::{S3Backend, S3File, S3Listing};
use crate::versioning::VersionVector;
use crate::watcher::{watch_folders, WatchHandle, WatchTarget};

/// Capacity of the event broadcast channel. Slow subscribers lag rather than
/// block producers.
const EVENT_CHANNEL_CAP: usize = 256;

/// Cheaply-clonable handle to the synchronization engine.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<EngineInner>,
}

struct EngineInner {
    paths: AppPaths,
    index: IndexDb,
    events: broadcast::Sender<EngineEvent>,
    state: RwLock<EngineState>,
    watch: Mutex<Option<WatchHandle>>,
    p2p: Mutex<Option<P2pNode>>,
    /// Connected storage backends, by remote id.
    backends: Mutex<std::collections::HashMap<String, Arc<S3Backend>>>,
    sync_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Set when local changes are detected; the sync loop reacts within
    /// seconds instead of waiting for the next full interval.
    dirty: std::sync::atomic::AtomicBool,
    /// E2E master passphrase, held only in memory (persisted by the shell in
    /// the OS credential store, never in config).
    e2e: Mutex<Option<String>>,
    /// (remote id, folder id) pairs whose last content push completed
    /// without errors; combined with an unchanged manifest this lets a pass
    /// skip all remote calls.
    clean_push: Mutex<std::collections::HashSet<(String, String)>>,
    /// (peer, folder) -> the remote and local index digests at the end of the
    /// last clean pull. While both still match there is provably nothing to
    /// do, so the pass skips fetching the index entirely.
    peer_digests: Mutex<std::collections::HashMap<(String, String), (String, String)>>,
    /// Active files-on-demand mounts, by folder id.
    #[cfg(windows)]
    mounts: Mutex<std::collections::HashMap<String, crate::cloud_files::OnDemandMount>>,
    /// Per-folder timestamp (ms) of the last completed sync pass.
    last_synced: Mutex<std::collections::HashMap<String, i64>>,
}

struct EngineState {
    identity: DeviceIdentity,
    config: AppConfig,
}

/// A snapshot of this device's identity and cluster membership, for the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub node_id: String,
    pub has_cluster: bool,
    /// The shareable cluster code (present only when this device is in a
    /// cluster). Treated as a secret by the UI.
    pub cluster_code: Option<String>,
}

/// A folder plus its current index statistics, for the UI dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderStatus {
    #[serde(flatten)]
    pub config: FolderConfig,
    pub stats: FolderStats,
    /// When this folder last completed a sync pass (ms), if it has this run.
    pub last_synced_ms: Option<i64>,
}

/// A storage connection plus live connectivity, for the UI.
#[derive(Debug, Clone, Serialize)]
pub struct RemoteStatus {
    #[serde(flatten)]
    pub config: RemoteConfig,
    pub connected: bool,
}

/// One folder as described in the device-independent workspace manifest
/// (published to every connection so a fresh machine can adopt it).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFolder {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub dev_mode: bool,
    #[serde(default)]
    pub disguise_mode: bool,
}

/// An adoptable folder together with where it was discovered, so the UI can
/// tell the user which machine or connection is offering it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredFolder {
    #[serde(flatten)]
    pub folder: WorkspaceFolder,
    /// Peer device name or storage connection name.
    pub source: String,
}

/// The workspace manifest stored as `<prefix>/workspace.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceManifest {
    pub version: u32,
    pub folders: Vec<WorkspaceFolder>,
    /// Applications the workspace expects (installed via winget/brew).
    #[serde(default)]
    pub apps: Vec<crate::config::WorkspaceApp>,
}

/// A conflict copy and the original file it relates to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictEntry {
    pub conflict_rel: String,
    pub original_rel: String,
}

/// Outcome of pulling one folder from one peer.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncStats {
    pub downloaded: u64,
    pub deleted: u64,
    pub conflicts: u64,
    pub local_wins: u64,
}

impl SyncStats {
    /// Whether any change was applied locally.
    pub fn changed(&self) -> bool {
        self.downloaded > 0 || self.deleted > 0 || self.conflicts > 0 || self.local_wins > 0
    }
}

/// Events broadcast from the engine to interested subscribers (the UI).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    /// A folder was (re)scanned; carries the change summary.
    FolderScanned {
        folder_id: String,
        summary: ReconcileSummary,
    },
    /// A folder's aggregate stats changed.
    FolderStats {
        folder_id: String,
        stats: FolderStats,
    },
    /// A folder finished syncing from a peer.
    PeerSynced {
        peer: String,
        folder_id: String,
        stats: SyncStats,
    },
    /// A human-readable log line.
    Log { level: String, message: String },
    /// Progress of an ongoing transfer batch (per file, and per chunk for
    /// large multipart uploads), so the UI can show a bar/speed/ETA.
    SyncProgress {
        transport: String,
        folder_id: String,
        /// "upload" or "download".
        phase: String,
        current_file: String,
        done_files: u64,
        total_files: u64,
        done_bytes: u64,
        total_bytes: u64,
    },
}

/// Emits throttled [`EngineEvent::SyncProgress`] events for one transfer
/// batch (one folder + phase). Byte updates stream in from the transport via
/// [`SyncProgressEmitter::byte_fn`].
#[derive(Clone)]
struct SyncProgressEmitter {
    engine: Engine,
    folder_id: String,
    /// Which transport is moving the bytes: "p2p" or "s3".
    transport: &'static str,
    phase: &'static str,
    total_files: u64,
    total_bytes: u64,
    state: Arc<Mutex<ProgressState>>,
}

struct ProgressState {
    current_file: String,
    done_files: u64,
    done_bytes: u64,
    last_emit: Option<std::time::Instant>,
}

impl SyncProgressEmitter {
    fn new(
        engine: &Engine,
        folder_id: &str,
        transport: &'static str,
        phase: &'static str,
        total_files: u64,
        total_bytes: u64,
    ) -> Self {
        Self {
            engine: engine.clone(),
            folder_id: folder_id.to_string(),
            transport,
            phase,
            total_files,
            total_bytes,
            state: Arc::new(Mutex::new(ProgressState {
                current_file: String::new(),
                done_files: 0,
                done_bytes: 0,
                last_emit: None,
            })),
        }
    }

    fn emit_locked(&self, state: &mut ProgressState, force: bool) {
        let throttled = matches!(state.last_emit, Some(t) if t.elapsed().as_millis() < 150);
        if throttled && !force {
            return;
        }
        state.last_emit = Some(std::time::Instant::now());
        self.engine.emit(EngineEvent::SyncProgress {
            transport: self.transport.into(),
            folder_id: self.folder_id.clone(),
            phase: self.phase.into(),
            current_file: state.current_file.clone(),
            done_files: state.done_files,
            total_files: self.total_files,
            done_bytes: state.done_bytes,
            total_bytes: self.total_bytes,
        });
    }

    /// Announce the file about to be transferred.
    fn start_file(&self, rel_path: &str) {
        let mut state = self.state.lock().unwrap();
        state.current_file = rel_path.to_string();
        self.emit_locked(&mut state, true);
    }

    /// Record transferred bytes (called per file or per multipart chunk).
    fn add_bytes(&self, n: u64) {
        let mut state = self.state.lock().unwrap();
        state.done_bytes += n;
        self.emit_locked(&mut state, false);
    }

    /// Mark the current file as finished; the final file forces an emit so
    /// the bar always reaches 100%.
    fn file_done(&self) {
        let mut state = self.state.lock().unwrap();
        state.done_files += 1;
        let force = state.done_files >= self.total_files;
        self.emit_locked(&mut state, force);
    }

    /// Adapter handed to the transport for per-chunk byte updates.
    fn byte_fn(&self) -> crate::transport_s3::ByteProgress {
        let emitter = self.clone();
        Arc::new(move |n| emitter.add_bytes(n))
    }
}

impl Engine {
    /// Initialize the engine rooted at `data_dir`, loading or creating the
    /// device identity, configuration, and index database.
    pub fn load(data_dir: impl Into<std::path::PathBuf>) -> Result<Self> {
        let paths = AppPaths::new(data_dir)?;

        let default_name = default_device_name();
        let identity = DeviceIdentity::load_or_create(paths.identity_file(), default_name)?;
        let mut config = AppConfig::load_or_default(paths.config_file())?;
        // Migrate the legacy single S3 connection into the remotes list.
        if config.remotes.is_empty() {
            if let Some(s3) = config.s3.take() {
                let name = if s3.bucket.is_empty() {
                    s3.provider.clone()
                } else {
                    s3.bucket.clone()
                };
                let remote = crate::config::RemoteConfig {
                    id: random_id(),
                    name,
                    storage: s3,
                    interval_secs: config.sync_interval_secs,
                };
                // Carry the uploaded-state cache over so the first pass
                // doesn't re-verify every object.
                let _ = std::fs::rename(
                    paths.data_dir.join("s3-uploaded.json"),
                    paths.data_dir.join(format!("uploaded-{}.json", remote.id)),
                );
                config.remotes.push(remote);
                config.save(paths.config_file())?;
            }
        }
        let index = IndexDb::open(paths.index_db())?;
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAP);

        Ok(Self {
            inner: Arc::new(EngineInner {
                paths,
                index,
                events,
                state: RwLock::new(EngineState { identity, config }),
                watch: Mutex::new(None),
                p2p: Mutex::new(None),
                backends: Mutex::new(std::collections::HashMap::new()),
                sync_task: Mutex::new(None),
                dirty: std::sync::atomic::AtomicBool::new(false),
                e2e: Mutex::new(None),
                clean_push: Mutex::new(std::collections::HashSet::new()),
                peer_digests: Mutex::new(std::collections::HashMap::new()),
                #[cfg(windows)]
                mounts: Mutex::new(std::collections::HashMap::new()),
                last_synced: Mutex::new(std::collections::HashMap::new()),
            }),
        })
    }

    /// On-disk paths used by this engine.
    pub fn paths(&self) -> &AppPaths {
        &self.inner.paths
    }

    /// Subscribe to engine events.
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    /// Emit an event to all subscribers (ignoring the no-subscriber case).
    pub fn emit(&self, event: EngineEvent) {
        let _ = self.inner.events.send(event);
    }

    fn state(&self) -> std::sync::RwLockReadGuard<'_, EngineState> {
        self.inner.state.read().expect("engine state poisoned")
    }

    fn state_mut(&self) -> std::sync::RwLockWriteGuard<'_, EngineState> {
        self.inner.state.write().expect("engine state poisoned")
    }

    fn persist_identity(&self, state: &EngineState) -> Result<()> {
        state.identity.save(self.inner.paths.identity_file())
    }

    fn persist_config(&self, state: &EngineState) -> Result<()> {
        state.config.save(self.inner.paths.config_file())
    }

    /// This device's `NodeId` string, used as the version-vector device key.
    pub fn local_device_id(&self) -> String {
        self.state().identity.node_id()
    }

    // ---- Identity / cluster -------------------------------------------------

    /// A UI-friendly snapshot of the device identity.
    pub fn device_info(&self) -> DeviceInfo {
        let state = self.state();
        DeviceInfo {
            name: state.identity.name().to_string(),
            node_id: state.identity.node_id(),
            has_cluster: state.identity.cluster().is_some(),
            cluster_code: state.identity.cluster().map(|c| c.to_code()),
        }
    }

    /// Rename this device.
    pub fn set_device_name(&self, name: impl Into<String>) -> Result<()> {
        let mut state = self.state_mut();
        state.identity.set_name(name);
        self.persist_identity(&state)
    }

    /// Create a brand-new cluster and return its shareable code.
    pub fn create_cluster(&self) -> Result<String> {
        let mut state = self.state_mut();
        let code = state.identity.create_cluster();
        self.persist_identity(&state)?;
        Ok(code)
    }

    /// Join an existing cluster from a shared code.
    pub fn join_cluster(&self, code: &str) -> Result<()> {
        let mut state = self.state_mut();
        state.identity.join_cluster(code)?;
        self.persist_identity(&state)
    }

    /// A single code that carries everything a second machine needs: the
    /// cluster secret and this device's node id. Pasting it is the whole
    /// setup — the other device pairs back automatically on first contact.
    pub fn invite_code(&self) -> Result<String> {
        let state = self.state();
        let cluster = state
            .identity
            .cluster()
            .ok_or_else(|| CoreError::Config("this device is not in a cluster yet".into()))?;
        Ok(format!(
            "{}.{}",
            cluster.to_code(),
            state.identity.node_id()
        ))
    }

    /// Accept an invite produced by [`Engine::invite_code`]: join its cluster
    /// and pair with the device that issued it.
    pub fn join_invite(&self, code: &str) -> Result<()> {
        let code = code.trim();
        let (cluster_code, node_id) = code
            .split_once('.')
            .ok_or_else(|| CoreError::Config("that invite code is malformed".into()))?;
        self.join_cluster(cluster_code)?;
        self.add_peer(node_id, "Nuevo dispositivo")?;
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    // ---- Folder configuration ----------------------------------------------

    /// A copy of the current configuration.
    pub fn config(&self) -> AppConfig {
        self.state().config.clone()
    }

    /// The list of configured folders.
    pub fn folders(&self) -> Vec<FolderConfig> {
        self.state().config.folders.clone()
    }

    /// Folders paired with their current index statistics.
    pub fn folder_statuses(&self) -> Result<Vec<FolderStatus>> {
        let folders = self.folders();
        let last_synced = self.inner.last_synced.lock().unwrap();
        let mut out = Vec::with_capacity(folders.len());
        for config in folders {
            let stats = self.inner.index.stats(&config.id)?;
            let last_synced_ms = last_synced.get(&config.id).copied();
            out.push(FolderStatus {
                config,
                stats,
                last_synced_ms,
            });
        }
        Ok(out)
    }

    /// Add a folder by path, generating a fresh random id, then scan it and
    /// (re)start watching. Returns the created folder configuration.
    pub fn add_folder_path(
        &self,
        path: impl Into<std::path::PathBuf>,
        label: impl Into<String>,
    ) -> Result<FolderConfig> {
        let folder = FolderConfig {
            id: random_id(),
            label: label.into(),
            path: path.into(),
            enabled: true,
            encrypted: false,
            on_demand: false,
            remotes: None,
            dev_mode: false,
            disguise_mode: false,
            exclude: Vec::new(),
            include: Vec::new(),
            backup_mode: false,
        };
        {
            let mut state = self.state_mut();
            state.config.folders.push(folder.clone());
            self.persist_config(&state)?;
        }
        // Initial scan + restart watchers to include the new folder.
        let _ = self.reconcile_folder(&folder.id);
        self.restart_watching()?;
        Ok(folder)
    }

    /// Add a folder using an explicit id, used to *link* a folder to the same
    /// one on another device (the id must match across devices). Scans it and
    /// restarts watching.
    pub fn add_linked_folder(
        &self,
        id: impl Into<String>,
        path: impl Into<std::path::PathBuf>,
        label: impl Into<String>,
    ) -> Result<FolderConfig> {
        let folder = FolderConfig {
            id: id.into(),
            label: label.into(),
            path: path.into(),
            enabled: true,
            encrypted: false,
            on_demand: false,
            remotes: None,
            dev_mode: false,
            disguise_mode: false,
            exclude: Vec::new(),
            include: Vec::new(),
            backup_mode: false,
        };
        {
            let mut state = self.state_mut();
            if state.config.folders.iter().any(|f| f.id == folder.id) {
                return Err(CoreError::Config(format!(
                    "a folder with id {} already exists",
                    folder.id
                )));
            }
            state.config.folders.push(folder.clone());
            self.persist_config(&state)?;
        }
        let _ = self.reconcile_folder(&folder.id);
        self.restart_watching()?;
        Ok(folder)
    }

    /// Remove a folder from the configuration by id and restart watching.
    /// For on-demand folders, also disconnects and unregisters the mount.
    pub fn remove_folder(&self, id: &str) -> Result<()> {
        {
            let mut state = self.state_mut();
            state.config.folders.retain(|f| f.id != id);
            self.persist_config(&state)?;
        }
        #[cfg(windows)]
        if let Some(mount) = self.inner.mounts.lock().unwrap().remove(id) {
            if let Err(e) = mount.unregister() {
                tracing::warn!("sync root unregister failed: {e}");
            }
        }
        self.restart_watching()
    }

    /// Pause or resume synchronization for a single folder. Disabled folders
    /// are skipped by scans, watchers and the sync loop, but stay configured.
    pub fn set_folder_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        {
            let mut state = self.state_mut();
            let folder = state
                .config
                .folders
                .iter_mut()
                .find(|f| f.id == id)
                .ok_or_else(|| CoreError::Config(format!("unknown folder id {id}")))?;
            folder.enabled = enabled;
            self.persist_config(&state)?;
        }
        self.restart_watching()
    }

    // ---- Conflicts ----------------------------------------------------------

    /// List Syncthing-style conflict copies present in a folder.
    pub fn list_conflicts(&self, folder_id: &str) -> Result<Vec<ConflictEntry>> {
        let root = self.folder_path(folder_id)?;
        let mut out = Vec::new();
        for entry in walkdir::WalkDir::new(&root).follow_links(false) {
            let entry = entry.map_err(|e| CoreError::Watch(e.to_string()))?;
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy();
            if !name.contains(".sync-conflict-") {
                continue;
            }
            if let Ok(rel) = entry.path().strip_prefix(&root) {
                let conflict_rel = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("/");
                let original_rel = original_rel_from_conflict(&conflict_rel)
                    .unwrap_or_else(|| conflict_rel.clone());
                out.push(ConflictEntry {
                    conflict_rel,
                    original_rel,
                });
            }
        }
        Ok(out)
    }

    /// Resolve a conflict: when `keep_conflict` is true the conflict copy
    /// replaces the original; otherwise the conflict copy is discarded.
    pub fn resolve_conflict(
        &self,
        folder_id: &str,
        conflict_rel: &str,
        keep_conflict: bool,
    ) -> Result<()> {
        let root = self.folder_path(folder_id)?;
        let conflict_abs = resolve_path(&root, conflict_rel);
        if keep_conflict {
            let original_rel = original_rel_from_conflict(conflict_rel)
                .ok_or_else(|| CoreError::Config("not a conflict file".into()))?;
            let original_abs = resolve_path(&root, &original_rel);
            std::fs::rename(&conflict_abs, &original_abs)?;
        } else {
            delete_local_file(&conflict_abs)?;
        }
        let _ = self.reconcile_folder(folder_id);
        Ok(())
    }

    // ---- Indexing -----------------------------------------------------------

    /// Look up a folder's absolute path from its id.
    fn folder_path(&self, folder_id: &str) -> Result<std::path::PathBuf> {
        self.state()
            .config
            .folders
            .iter()
            .find(|f| f.id == folder_id)
            .map(|f| f.path.clone())
            .ok_or_else(|| CoreError::Config(format!("unknown folder id {folder_id}")))
    }

    /// Reconcile a single folder against disk and emit the resulting events.
    pub fn reconcile_folder(&self, folder_id: &str) -> Result<ReconcileSummary> {
        let root = self.folder_path(folder_id)?;
        let device = self.local_device_id();
        let filter = self
            .folders()
            .into_iter()
            .find(|f| f.id == folder_id)
            .map(|f| build_scan_filter(&f))
            .unwrap_or_default();
        let summary = self
            .inner
            .index
            .reconcile_folder(folder_id, &root, &device, &filter)?;

        if summary.has_changes() {
            // Nudge the sync loop so edits reach peers/bucket within seconds.
            self.inner
                .dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.emit(EngineEvent::FolderScanned {
            folder_id: folder_id.to_string(),
            summary: summary.clone(),
        });
        if let Ok(stats) = self.inner.index.stats(folder_id) {
            self.emit(EngineEvent::FolderStats {
                folder_id: folder_id.to_string(),
                stats,
            });
        }
        Ok(summary)
    }

    /// Reconcile every enabled folder.
    pub fn scan_all(&self) -> Result<()> {
        for folder in self.folders() {
            if !folder.enabled || folder.on_demand {
                continue;
            }
            if let Err(e) = self.reconcile_folder(&folder.id) {
                tracing::warn!("scan of {} failed: {e}", folder.label);
            }
        }
        Ok(())
    }

    // ---- Watching -----------------------------------------------------------

    /// Start (or restart) filesystem watchers for all enabled folders. On any
    /// change the affected folder is reconciled in the background.
    pub fn restart_watching(&self) -> Result<()> {
        let targets: Vec<WatchTarget> = self
            .folders()
            .into_iter()
            .filter(|f| f.enabled && !f.on_demand && f.path.exists())
            .map(|f| WatchTarget {
                folder_id: f.id,
                root: f.path,
            })
            .collect();

        if targets.is_empty() {
            *self.inner.watch.lock().unwrap() = None;
            return Ok(());
        }

        let engine = self.clone();
        let handle = watch_folders(targets, move |folder_id| {
            if let Err(e) = engine.reconcile_folder(&folder_id) {
                tracing::warn!("reconcile after watch event failed: {e}");
            }
        })?;

        *self.inner.watch.lock().unwrap() = Some(handle);
        Ok(())
    }

    /// Convenience for startup: scan everything once, then begin watching.
    pub fn start(&self) -> Result<()> {
        self.scan_all()?;
        self.restart_watching()
    }

    // ---- Peers --------------------------------------------------------------

    /// The list of paired peer devices.
    pub fn peers(&self) -> Vec<PeerConfig> {
        self.state().config.peers.clone()
    }

    /// Pair a new peer device by its `EndpointId` string. Ignores duplicates
    /// and refuses to add this device itself.
    pub fn add_peer(&self, node_id: impl Into<String>, label: impl Into<String>) -> Result<()> {
        let node_id = node_id.into();
        if node_id == self.local_device_id() {
            return Err(CoreError::Config("cannot pair a device with itself".into()));
        }
        let mut state = self.state_mut();
        if state.config.peers.iter().any(|p| p.node_id == node_id) {
            return Ok(());
        }
        state.config.peers.push(PeerConfig {
            node_id,
            label: label.into(),
        });
        self.persist_config(&state)
    }

    /// Remove a paired peer by its `EndpointId`.
    pub fn remove_peer(&self, node_id: &str) -> Result<()> {
        let mut state = self.state_mut();
        state.config.peers.retain(|p| p.node_id != node_id);
        self.persist_config(&state)
    }

    // ---- Guests -------------------------------------------------------------

    /// Mint an invitation granting someone else access to `folders` and
    /// nothing else. The returned code carries a fresh token, never the
    /// cluster secret, so redeeming it cannot turn into full membership.
    pub fn create_guest_invite(
        &self,
        label: impl Into<String>,
        folders: Vec<String>,
        writable: bool,
    ) -> Result<String> {
        let label = label.into();
        if folders.is_empty() {
            return Err(CoreError::Config(
                "pick at least one folder to share".into(),
            ));
        }
        let known: Vec<String> = self.folders().into_iter().map(|f| f.id).collect();
        if let Some(missing) = folders.iter().find(|id| !known.contains(id)) {
            return Err(CoreError::Config(format!("unknown folder: {missing}")));
        }

        let token = crate::identity::generate_guest_token();
        let mut state = self.state_mut();
        state.config.guests.push(GuestConfig {
            token: token.clone(),
            label,
            folders,
            node_id: None,
            writable,
        });
        let code = format!("guest.{token}.{}", state.identity.node_id());
        self.persist_config(&state)?;
        Ok(code)
    }

    /// Accept an invitation issued by [`Engine::create_guest_invite`].
    ///
    /// Unlike [`Engine::join_invite`] this joins no cluster and adds no peer:
    /// the host is recorded as someone we hold a token for, and the folders
    /// they shared show up in discovery like any other adoptable folder.
    pub fn join_guest_invite(&self, code: &str) -> Result<String> {
        let rest = code
            .trim()
            .strip_prefix("guest.")
            .ok_or_else(|| CoreError::Config("that is not a guest invite code".into()))?;
        let (token, node_id) = rest
            .split_once('.')
            .ok_or_else(|| CoreError::Config("that invite code is malformed".into()))?;
        if token.is_empty() || node_id.is_empty() {
            return Err(CoreError::Config("that invite code is malformed".into()));
        }
        if node_id == self.local_device_id() {
            return Err(CoreError::Config(
                "that invite was issued by this very device".into(),
            ));
        }

        let mut state = self.state_mut();
        state.config.hosts.retain(|h| h.node_id != node_id);
        state.config.hosts.push(HostConfig {
            node_id: node_id.to_string(),
            label: format!("{}…", &node_id[..node_id.len().min(8)]),
            token: token.to_string(),
        });
        self.persist_config(&state)?;
        drop(state);
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(node_id.to_string())
    }

    /// Guests this device has invited, redeemed or not.
    pub fn guests(&self) -> Vec<GuestConfig> {
        self.state().config.guests.clone()
    }

    /// People who invited this device.
    pub fn hosts(&self) -> Vec<HostConfig> {
        self.state().config.hosts.clone()
    }

    /// Withdraw an invitation. The guest loses access on their next request,
    /// including any invite code that was never redeemed.
    pub fn revoke_guest(&self, token: &str) -> Result<()> {
        let mut state = self.state_mut();
        state.config.guests.retain(|g| g.token != token);
        self.persist_config(&state)
    }

    /// Change which folders a guest may read.
    pub fn set_guest_folders(&self, token: &str, folders: Vec<String>) -> Result<()> {
        let mut state = self.state_mut();
        let guest = state
            .config
            .guests
            .iter_mut()
            .find(|g| g.token == token)
            .ok_or_else(|| CoreError::Config("no such guest".into()))?;
        guest.folders = folders;
        self.persist_config(&state)
    }

    /// Stop syncing with a host that invited us.
    pub fn leave_host(&self, node_id: &str) -> Result<()> {
        let mut state = self.state_mut();
        state.config.hosts.retain(|h| h.node_id != node_id);
        self.persist_config(&state)
    }

    /// The folders `peer` is limited to, or `None` when they are one of our
    /// own machines and see everything.
    fn guest_folders(&self, peer: &str) -> Option<Vec<String>> {
        let state = self.state();
        if state.config.peers.iter().any(|p| p.node_id == peer) {
            return None;
        }
        state
            .config
            .guests
            .iter()
            .find(|g| g.node_id.as_deref() == Some(peer))
            .map(|g| g.folders.clone())
    }

    /// Whether `peer` may read `folder`. Unknown callers get nothing: a device
    /// that is neither a paired machine nor a redeemed guest is refused even
    /// if it somehow reached this far.
    fn may_read(&self, peer: &str, folder: &str) -> bool {
        let state = self.state();
        if state.config.peers.iter().any(|p| p.node_id == peer) {
            return true;
        }
        state
            .config
            .guests
            .iter()
            .any(|g| g.node_id.as_deref() == Some(peer) && g.folders.iter().any(|f| f == folder))
    }

    /// Check a guest proof and, the first time it is used, bind the token to
    /// the device that redeemed it so the code cannot be shared onwards.
    fn authorize_guest(&self, peer: &str, auth: &str, device_name: &str) -> bool {
        let me = self.local_device_id();
        let mut state = self.state_mut();

        let Some(guest) = state.config.guests.iter_mut().find(|g| {
            // Already bound guests must match on device as well as token.
            let bound_ok = g.node_id.as_deref().is_none_or(|bound| bound == peer);
            bound_ok && crate::identity::guest_proof(&g.token, peer, &me) == auth
        }) else {
            return false;
        };

        if guest.node_id.is_some() {
            return true;
        }

        guest.node_id = Some(peer.to_string());
        if !device_name.is_empty() {
            guest.label = device_name.to_string();
        }
        let label = guest.label.clone();
        let shared = guest.folders.len();
        if let Err(e) = self.persist_config(&state) {
            tracing::warn!("could not record guest {label}: {e}");
        }
        drop(state);
        self.emit(EngineEvent::Log {
            level: "info".into(),
            message: format!("Guest {label} joined with access to {shared} folder(s)"),
        });
        true
    }

    // ---- P2P transport ------------------------------------------------------

    /// Whether the P2P node is currently running.
    pub fn p2p_running(&self) -> bool {
        self.inner.p2p.lock().unwrap().is_some()
    }

    /// Start the iroh P2P node (idempotent). Must be called from within a
    /// Tokio runtime.
    pub async fn start_p2p(&self) -> Result<()> {
        if self.p2p_running() {
            return Ok(());
        }
        let secret = self.state().identity.secret_key_bytes();
        let handler: Arc<dyn P2pHandler> = Arc::new(self.clone());
        let node = P2pNode::spawn(secret, handler).await?;
        let node_id = node.node_id();
        *self.inner.p2p.lock().unwrap() = Some(node);
        self.emit(EngineEvent::Log {
            level: "info".into(),
            message: format!("P2P node online: {node_id}"),
        });
        tracing::info!(%node_id, "p2p node started");
        Ok(())
    }

    /// Open a connection to a peer (the P2P node must be running).
    pub async fn connect_peer(&self, node_id: &str) -> Result<PeerConnection> {
        // Clone the endpoint out from under the lock so we never hold the std
        // Mutex across an `.await`.
        let endpoint = {
            let guard = self.inner.p2p.lock().unwrap();
            guard
                .as_ref()
                .ok_or_else(|| CoreError::Config("p2p node is not running".into()))?
                .endpoint()
        };
        let (auth, device_name) = self.credentials_for(node_id);
        crate::transport_p2p::connect_via(&endpoint, node_id, auth, device_name).await
    }

    // ---- Synchronization ----------------------------------------------------

    /// Pull a single folder from a single peer, applying the version-vector
    /// reconciliation decisions (including conflict copies).
    pub async fn pull_folder_from_peer(&self, peer: &str, folder_id: &str) -> Result<SyncStats> {
        let root = self.folder_path(folder_id)?;
        let conn = self.connect_peer(peer).await?;

        // Nothing can have changed on either side if both fingerprints still
        // match the ones from the last clean pull, so the index (which can be
        // megabytes on a large folder) never crosses the wire.
        let cache_key = (peer.to_string(), folder_id.to_string());
        let local_digest = crate::index::index_digest(&self.inner.index.list_all(folder_id)?);
        let remote_digest = conn.fetch_index_digest(folder_id).await.ok();
        if let Some(remote_digest) = &remote_digest {
            let cached = self
                .inner
                .peer_digests
                .lock()
                .unwrap()
                .get(&cache_key)
                .cloned();
            if cached.as_ref() == Some(&(remote_digest.clone(), local_digest.clone())) {
                return Ok(SyncStats::default());
            }
        }

        let remote_index = conn.fetch_index(folder_id).await?;
        let mut stats = SyncStats::default();

        // Decide everything first: the cheap metadata-only outcomes are applied
        // straight away, and the downloads are collected so the progress bar
        // knows its file and byte totals before the first byte moves.
        let mut downloads = Vec::new();
        for remote in remote_index {
            let local = self.inner.index.get(folder_id, &remote.rel_path)?;
            let dest = resolve_path(&root, &remote.rel_path);

            match decide(local.as_ref(), &remote) {
                SyncDecision::Skip => {}
                SyncDecision::Fetch { version } => downloads.push((remote, version, false)),
                SyncDecision::ConflictFetch { version } => downloads.push((remote, version, true)),
                SyncDecision::Delete { version } => {
                    delete_local_file(&dest)?;
                    self.record_tombstone(folder_id, &remote.rel_path, version)?;
                    stats.deleted += 1;
                }
                SyncDecision::ConflictDelete { version } => {
                    make_conflict_copy(&root, &remote.rel_path, peer)?;
                    delete_local_file(&dest)?;
                    self.record_tombstone(folder_id, &remote.rel_path, version)?;
                    stats.deleted += 1;
                    stats.conflicts += 1;
                }
                SyncDecision::LocalWins { version } => {
                    if let Some(mut l) = local {
                        l.version = version;
                        l.updated_ms = now_ms();
                        self.inner.index.upsert(folder_id, &l)?;
                        stats.local_wins += 1;
                    }
                }
            }
        }

        if downloads.is_empty() {
            self.remember_digests(cache_key, remote_digest, folder_id);
            return Ok(stats);
        }

        let total_bytes: u64 = downloads.iter().map(|(r, _, _)| r.size).sum();
        let progress = SyncProgressEmitter::new(
            self,
            folder_id,
            "p2p",
            "download",
            downloads.len() as u64,
            total_bytes,
        );
        let byte_fn = progress.byte_fn();

        // Several files in flight at once: QUIC multiplexes them over the one
        // connection, so the per-file round trip overlaps with real transfer
        // instead of being paid serially.
        let fetched: Vec<Result<_>> = futures::stream::iter(downloads)
            .map(|(remote, version, conflict)| {
                let (conn, root, progress, byte_fn) = (&conn, &root, &progress, byte_fn.clone());
                async move {
                    let dest = resolve_path(root, &remote.rel_path);
                    if conflict {
                        make_conflict_copy(root, &remote.rel_path, peer)?;
                    }
                    progress.start_file(&remote.rel_path);
                    let found = conn
                        .fetch_file(
                            folder_id,
                            &remote.rel_path,
                            &dest,
                            &remote.hash,
                            Some(byte_fn),
                        )
                        .await?;
                    progress.file_done();
                    Ok((remote, version, conflict, found))
                }
            })
            .buffer_unordered(crate::transport_p2p::MAX_CONCURRENT_FILES)
            .collect()
            .await;

        // The index is only touched here, on the single-threaded tail, so a
        // file that failed mid-transfer is simply retried on the next pass.
        let mut had_errors = false;
        for outcome in fetched {
            match outcome {
                Ok((remote, version, conflict, true)) => {
                    self.record_present(folder_id, &remote, version)?;
                    stats.downloaded += 1;
                    if conflict {
                        stats.conflicts += 1;
                    }
                }
                Ok((_, _, _, false)) => {}
                Err(e) => {
                    had_errors = true;
                    tracing::warn!("p2p fetch from {peer} failed: {e}");
                }
            }
        }

        // Only a pass that moved everything it meant to may be skipped next
        // time; otherwise the failed files would never be retried.
        if !had_errors {
            self.remember_digests(cache_key, remote_digest, folder_id);
        }

        Ok(stats)
    }

    /// Record the index fingerprints that let the next pass against this peer
    /// and folder be skipped.
    fn remember_digests(
        &self,
        key: (String, String),
        remote_digest: Option<String>,
        folder_id: &str,
    ) {
        let (Some(remote), Ok(local)) = (remote_digest, self.inner.index.list_all(folder_id))
        else {
            return;
        };
        self.inner
            .peer_digests
            .lock()
            .unwrap()
            .insert(key, (remote, crate::index::index_digest(&local)));
    }

    /// Record that a freshly-downloaded file is now present locally, matching
    /// the remote content so the watcher will not treat it as a local edit.
    fn record_present(
        &self,
        folder_id: &str,
        remote: &IndexedFile,
        version: VersionVector,
    ) -> Result<()> {
        let entry = IndexedFile {
            rel_path: remote.rel_path.clone(),
            size: remote.size,
            mtime_ms: remote.mtime_ms,
            hash: remote.hash.clone(),
            deleted: false,
            version,
            updated_ms: now_ms(),
        };
        self.inner.index.upsert(folder_id, &entry)
    }

    /// Record a tombstone for a deleted path.
    fn record_tombstone(
        &self,
        folder_id: &str,
        rel_path: &str,
        version: VersionVector,
    ) -> Result<()> {
        let entry = IndexedFile {
            rel_path: rel_path.to_string(),
            size: 0,
            mtime_ms: now_ms(),
            hash: String::new(),
            deleted: true,
            version,
            updated_ms: now_ms(),
        };
        self.inner.index.upsert(folder_id, &entry)
    }

    /// Provide (or clear) the E2E master passphrase for this run.
    pub fn set_e2e_master(&self, master: Option<String>) {
        *self.inner.e2e.lock().unwrap() = master.filter(|m| !m.is_empty());
        // Encrypted folders may have been skipped while the key was missing.
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether an E2E master passphrase is currently available.
    pub fn e2e_configured(&self) -> bool {
        self.inner.e2e.lock().unwrap().is_some()
    }

    /// Toggle end-to-end encryption for a folder. Contents re-upload in the
    /// new form on the next sync pass.
    pub fn set_folder_encrypted(&self, id: &str, encrypted: bool) -> Result<()> {
        if encrypted && !self.e2e_configured() {
            return Err(CoreError::Config(
                "set the E2E key in Settings first".into(),
            ));
        }
        {
            let mut state = self.state_mut();
            let folder = state
                .config
                .folders
                .iter_mut()
                .find(|f| f.id == id)
                .ok_or_else(|| CoreError::Config(format!("unknown folder: {id}")))?;
            folder.encrypted = encrypted;
            self.persist_config(&state)?;
        }
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// The derived encryption key for a folder, if it is E2E-encrypted.
    /// Errors when the folder is encrypted but no master key is available.
    fn folder_enc_key(&self, folder_id: &str) -> Result<Option<[u8; 32]>> {
        match self.folders().into_iter().find(|f| f.id == folder_id) {
            Some(f) if f.encrypted => {
                let master = self
                    .inner
                    .e2e
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or_else(|| CoreError::Config("E2E key not set".into()))?;
                Ok(Some(crate::crypto::folder_key(&master, &f.id)))
            }
            _ => Ok(None),
        }
    }

    /// Scratch path for staging encrypted uploads/downloads.
    fn crypto_temp(&self, tag: &str) -> std::path::PathBuf {
        let dir = self.inner.paths.blobs_dir();
        let _ = std::fs::create_dir_all(&dir);
        dir.join(format!("e2e-{}-{}.tmp", tag, now_ms()))
    }

    /// Download one file from the bucket, decrypting when the folder is E2E.
    async fn s3_fetch_file(
        &self,
        backend: &S3Backend,
        peer_root: &str,
        rel: &str,
        dest: &std::path::Path,
        dec_key: Option<&[u8; 32]>,
        on_bytes: Option<crate::transport_s3::ByteProgress>,
    ) -> Result<bool> {
        match dec_key {
            None => backend.get_file_to(peer_root, rel, dest, on_bytes).await,
            Some(key) => {
                let tmp = self.crypto_temp("dl");
                let got = backend.get_file_to(peer_root, rel, &tmp, on_bytes).await?;
                if !got {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    return Ok(false);
                }
                let res = crate::crypto::decrypt_file(key, &tmp, dest).await;
                let _ = tokio::fs::remove_file(&tmp).await;
                res.map(|_| true)
            }
        }
    }

    /// Record that a folder completed a sync pass just now.
    fn mark_synced(&self, folder_id: &str) {
        self.inner
            .last_synced
            .lock()
            .unwrap()
            .insert(folder_id.to_string(), now_ms());
    }

    /// Emit folder stats + a peer-synced event when a pass changed something.
    fn emit_sync_result(&self, peer: &str, folder_id: &str, stats: SyncStats) {
        if !stats.changed() {
            return;
        }
        if let Ok(folder_stats) = self.inner.index.stats(folder_id) {
            self.emit(EngineEvent::FolderStats {
                folder_id: folder_id.to_string(),
                stats: folder_stats,
            });
        }
        self.emit(EngineEvent::PeerSynced {
            peer: peer.to_string(),
            folder_id: folder_id.to_string(),
            stats,
        });
    }

    /// Folder ids that participate in synchronization.
    fn sync_folder_ids(&self) -> Vec<String> {
        self.folders()
            .into_iter()
            .filter(|f| f.enabled && !f.on_demand)
            .map(|f| f.id)
            .collect()
    }

    /// Folder ids routed to one connection: folders with no routing sync to
    /// every connection; folders with a list sync only to the listed ones.
    fn sync_folder_ids_for(&self, remote_id: &str) -> Vec<String> {
        self.folders()
            .into_iter()
            .filter(|f| f.enabled && !f.on_demand)
            .filter(|f| {
                f.remotes
                    .as_ref()
                    .is_none_or(|list| list.iter().any(|r| r == remote_id))
            })
            .map(|f| f.id)
            .collect()
    }

    /// Set a folder's scan filters (developer .gitignore mode / disguise
    /// project mode). Newly-ignored files tombstone on the next scan and are
    /// removed from cloud copies by the sync loop.
    pub fn set_folder_filters(&self, id: &str, dev_mode: bool, disguise_mode: bool) -> Result<()> {
        {
            let mut state = self.state_mut();
            let folder = state
                .config
                .folders
                .iter_mut()
                .find(|f| f.id == id)
                .ok_or_else(|| CoreError::Config(format!("unknown folder: {id}")))?;
            folder.dev_mode = dev_mode;
            folder.disguise_mode = disguise_mode;
            self.persist_config(&state)?;
        }
        // Rescan so the new filters take effect immediately.
        let _ = self.reconcile_folder(id);
        Ok(())
    }

    /// Set a folder's advanced rules: custom exclude globs, selected
    /// subfolders (empty = all) and backup mode. Rescans right away.
    pub fn set_folder_rules(
        &self,
        id: &str,
        exclude: Vec<String>,
        include: Vec<String>,
        backup_mode: bool,
    ) -> Result<()> {
        {
            let mut state = self.state_mut();
            let folder = state
                .config
                .folders
                .iter_mut()
                .find(|f| f.id == id)
                .ok_or_else(|| CoreError::Config(format!("unknown folder: {id}")))?;
            folder.exclude = exclude;
            folder.include = include;
            folder.backup_mode = backup_mode;
            self.persist_config(&state)?;
        }
        let _ = self.reconcile_folder(id);
        Ok(())
    }

    /// Choose which connections a folder syncs against (`None` = all).
    pub fn set_folder_remotes(&self, id: &str, remotes: Option<Vec<String>>) -> Result<()> {
        {
            let mut state = self.state_mut();
            let folder = state
                .config
                .folders
                .iter_mut()
                .find(|f| f.id == id)
                .ok_or_else(|| CoreError::Config(format!("unknown folder: {id}")))?;
            folder.remotes = remotes;
            self.persist_config(&state)?;
        }
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// Everyone this device pulls from, and which folders to ask each for.
    ///
    /// Our own machines are asked for everything. A host is asked for
    /// everything too — they enforce their own guest list and answer with an
    /// empty index for anything we were not granted, which the pull loop
    /// treats as "nothing to do" rather than as a deletion. A guest is only
    /// pulled from when we let them write, and only for what we shared.
    fn pull_targets(&self, folders: &[String]) -> Vec<(String, String, Vec<String>)> {
        let state = self.state();
        let mut targets: Vec<(String, String, Vec<String>)> = state
            .config
            .peers
            .iter()
            .map(|p| (p.node_id.clone(), p.label.clone(), folders.to_vec()))
            .chain(
                state
                    .config
                    .hosts
                    .iter()
                    .map(|h| (h.node_id.clone(), h.label.clone(), folders.to_vec())),
            )
            .collect();

        for guest in &state.config.guests {
            let Some(node_id) = guest.node_id.clone() else {
                continue;
            };
            if !guest.writable || targets.iter().any(|(id, _, _)| *id == node_id) {
                continue;
            }
            let shared: Vec<String> = guest
                .folders
                .iter()
                .filter(|id| folders.contains(id))
                .cloned()
                .collect();
            if !shared.is_empty() {
                targets.push((node_id, guest.label.clone(), shared));
            }
        }
        targets
    }

    /// Pull from every P2P partner.
    async fn p2p_pass(&self, folders: &[String]) {
        for (node_id, label, wanted) in self.pull_targets(folders) {
            for folder_id in &wanted {
                match self.pull_folder_from_peer(&node_id, folder_id).await {
                    Ok(stats) => {
                        self.emit_sync_result(&node_id, folder_id, stats);
                        self.mark_synced(folder_id);
                    }
                    Err(e) => tracing::warn!("sync from {label} failed: {e}"),
                }
            }
        }
    }

    /// Push + pull every folder against one storage connection.
    async fn s3_pass(&self, remote: &RemoteConfig, backend: &Arc<S3Backend>, folders: &[String]) {
        // Keep the adoptable workspace manifest current (skipped when
        // unchanged, so this is free on idle passes).
        if let Ok(body) = serde_json::to_vec(&self.workspace_manifest()) {
            if let Err(e) = backend.put_workspace(&body).await {
                tracing::debug!("workspace publish to {} failed: {e}", remote.name);
            }
        }
        for folder_id in folders {
            match self.s3_sync_folder(&remote.id, backend, folder_id).await {
                Ok(_) => self.mark_synced(folder_id),
                Err(e) => {
                    tracing::warn!("sync of {folder_id} against {} failed: {e}", remote.name);
                    let label = self
                        .folders()
                        .into_iter()
                        .find(|f| f.id == *folder_id)
                        .map(|f| f.label)
                        .unwrap_or_else(|| folder_id.clone());
                    self.emit(EngineEvent::Log {
                        level: "error".into(),
                        message: format!("Sync of '{label}' with '{}' failed: {e}", remote.name),
                    });
                }
            }
        }
    }

    /// What kind of machine this is (permanent / temporary / show).
    pub fn machine_profile(&self) -> String {
        self.state().config.machine_profile.clone()
    }

    /// Change this machine's profile.
    pub fn set_machine_profile(&self, profile: String) -> Result<()> {
        let mut state = self.state_mut();
        state.config.machine_profile = profile;
        self.persist_config(&state)
    }

    /// Leave this computer: push pending changes one last time, then remove
    /// the workspace from this machine — local folder copies (when
    /// `delete_files`), index, identity, caches and configuration. Cloud and
    /// peer copies are untouched. The caller clears OS credentials and exits.
    pub async fn leave_computer(&self, delete_files: bool) -> Result<()> {
        // Final best-effort push so nothing is lost.
        let _ = self.sync_once().await;

        // Stop background machinery.
        if let Some(task) = self.inner.sync_task.lock().unwrap().take() {
            task.abort();
        }
        *self.inner.watch.lock().unwrap() = None;
        #[cfg(windows)]
        {
            let mounts: Vec<_> = {
                let mut map = self.inner.mounts.lock().unwrap();
                map.drain().map(|(_, m)| m).collect()
            };
            for mount in mounts {
                let _ = mount.unregister();
            }
        }
        self.inner.backends.lock().unwrap().clear();

        // Remove local copies of the workspace.
        let folders = self.folders();
        if delete_files {
            for f in &folders {
                let _ = std::fs::remove_dir_all(&f.path);
            }
        }

        // Wipe configuration, index and per-remote caches; forget identity.
        {
            let mut state = self.state_mut();
            state.config = AppConfig::default();
            self.persist_config(&state)?;
        }
        let _ = self.inner.index.wipe();
        let dir = self.inner.paths.data_dir.clone();
        let _ = std::fs::remove_file(dir.join("identity.json"));
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("uploaded-") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir.join("blobs"));
        tracing::info!("workspace removed from this machine");
        Ok(())
    }

    /// The applications declared in this workspace.
    pub fn workspace_apps(&self) -> Vec<crate::config::WorkspaceApp> {
        self.state().config.apps.clone()
    }

    /// Replace the workspace app list (republished on the next pass).
    pub fn set_workspace_apps(&self, apps: Vec<crate::config::WorkspaceApp>) -> Result<()> {
        {
            let mut state = self.state_mut();
            state.config.apps = apps;
            self.persist_config(&state)?;
        }
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// The device-independent description of this workspace (no paths).
    fn workspace_manifest(&self) -> WorkspaceManifest {
        WorkspaceManifest {
            version: 1,
            apps: self.workspace_apps(),
            folders: self
                .folders()
                .into_iter()
                .filter(|f| !f.on_demand)
                .map(|f| WorkspaceFolder {
                    id: f.id,
                    label: f.label,
                    encrypted: f.encrypted,
                    dev_mode: f.dev_mode,
                    disguise_mode: f.disguise_mode,
                })
                .collect(),
        }
    }

    /// Read a connection's raw workspace manifest, if any.
    async fn fetch_manifest(&self, remote: Option<&str>) -> Result<Option<WorkspaceManifest>> {
        let backend = self.backend_for(remote)?;
        let Some(body) = backend.get_workspace().await? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(&body)?))
    }

    /// Read one peer's workspace manifest over P2P.
    async fn fetch_peer_manifest(&self, node_id: &str) -> Result<Option<WorkspaceManifest>> {
        let conn = self.connect_peer(node_id).await?;
        let body = conn.fetch_workspace().await?;
        if body.is_empty() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&body)?))
    }

    /// Every workspace manifest this device can currently see, labelled by
    /// origin: one per online storage connection plus one per reachable peer.
    /// A source that is offline, or a peer still running a build without the
    /// workspace request, is skipped rather than failing the whole discovery.
    async fn discover_manifests(&self) -> Vec<(String, WorkspaceManifest)> {
        let mut found = Vec::new();

        for remote in self.remotes() {
            match self.fetch_manifest(Some(&remote.id)).await {
                Ok(Some(manifest)) => found.push((remote.name.clone(), manifest)),
                Ok(None) => {}
                Err(e) => tracing::debug!("workspace from {} unavailable: {e}", remote.name),
            }
        }

        // Hosts are included so the folders someone shared with us show up
        // alongside our own; they only ever send back what we were granted.
        for (node_id, label, _) in self.pull_targets(&[]) {
            match self.fetch_peer_manifest(&node_id).await {
                Ok(Some(manifest)) => found.push((label, manifest)),
                Ok(None) => {}
                Err(e) => tracing::debug!("workspace from {label} unavailable: {e}"),
            }
        }

        found
    }

    /// Manifests to adopt from: one named connection, or everything reachable.
    async fn adoption_sources(
        &self,
        remote: Option<&str>,
    ) -> Result<Vec<(String, WorkspaceManifest)>> {
        let Some(id) = remote else {
            return Ok(self.discover_manifests().await);
        };
        let name = self
            .remotes()
            .into_iter()
            .find(|r| r.id == id)
            .map(|r| r.name)
            .unwrap_or_else(|| id.to_string());
        Ok(self
            .fetch_manifest(Some(id))
            .await?
            .map(|manifest| vec![(name, manifest)])
            .unwrap_or_default())
    }

    /// Folders published by peers and connections that this device has not
    /// configured yet, deduplicated by id (the first source offering a folder
    /// wins, since the contents converge anyway).
    pub async fn fetch_workspace(&self, remote: Option<&str>) -> Result<Vec<DiscoveredFolder>> {
        let local: std::collections::HashSet<String> =
            self.folders().into_iter().map(|f| f.id).collect();
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();

        for (source, manifest) in self.adoption_sources(remote).await? {
            for folder in manifest.folders {
                if local.contains(&folder.id) || !seen.insert(folder.id.clone()) {
                    continue;
                }
                out.push(DiscoveredFolder {
                    folder,
                    source: source.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Adopt workspace folders on this device: each selected folder is
    /// linked by its shared id under `base_path/<label>`, inheriting filters
    /// and encryption flags. Contents arrive through the normal sync flow.
    /// Returns how many folders were adopted.
    pub async fn adopt_workspace(
        &self,
        remote: Option<&str>,
        base_path: std::path::PathBuf,
        folder_ids: Vec<String>,
    ) -> Result<u32> {
        let sources = self.adoption_sources(remote).await?;
        let local_ids: std::collections::HashSet<String> =
            self.folders().into_iter().map(|f| f.id).collect();

        let mut selected: Vec<WorkspaceFolder> = Vec::new();
        let mut apps: Vec<crate::config::WorkspaceApp> = Vec::new();
        for (_, manifest) in sources {
            for f in manifest.folders {
                if !folder_ids.contains(&f.id)
                    || local_ids.contains(&f.id)
                    || selected.iter().any(|s| s.id == f.id)
                {
                    continue;
                }
                selected.push(f);
            }
            for app in manifest.apps {
                if !apps.iter().any(|a| a.name == app.name) {
                    apps.push(app);
                }
            }
        }

        // Adopting a workspace also brings its app list (merged by name).
        {
            let mut state = self.state_mut();
            for app in &apps {
                if !state.config.apps.iter().any(|a| a.name == app.name) {
                    state.config.apps.push(app.clone());
                }
            }
            self.persist_config(&state)?;
        }
        if selected.is_empty() {
            return Ok(0);
        }
        if selected.iter().any(|f| f.encrypted) && !self.e2e_configured() {
            return Err(CoreError::Config(
                "some folders are E2E-encrypted; set the E2E key in Settings first".into(),
            ));
        }

        let mut adopted = 0u32;
        {
            let mut state = self.state_mut();
            for f in &selected {
                let dir = sanitize_dir_name(&f.label);
                let path = base_path.join(dir);
                std::fs::create_dir_all(&path)?;
                state.config.folders.push(FolderConfig {
                    id: f.id.clone(),
                    label: f.label.clone(),
                    path,
                    enabled: true,
                    encrypted: f.encrypted,
                    on_demand: false,
                    remotes: None,
                    dev_mode: f.dev_mode,
                    disguise_mode: f.disguise_mode,
                    exclude: Vec::new(),
                    include: Vec::new(),
                    backup_mode: false,
                });
                adopted += 1;
            }
            self.persist_config(&state)?;
        }
        self.restart_watching()?;
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.emit(EngineEvent::Log {
            level: "info".into(),
            message: format!("Adopted {adopted} workspace folder(s); downloading"),
        });
        Ok(adopted)
    }

    /// Run a full synchronization pass: P2P peers plus every connected
    /// storage connection.
    pub async fn sync_once(&self) -> Result<()> {
        let folders = self.sync_folder_ids();
        if self.p2p_running() {
            self.p2p_pass(&folders).await;
        }
        for (remote, backend) in self.connected_remotes() {
            let routed = self.sync_folder_ids_for(&remote.id);
            self.s3_pass(&remote, &backend, &routed).await;
        }
        #[cfg(windows)]
        if self.s3_running() {
            self.refresh_on_demand().await;
        }
        Ok(())
    }

    // ---- Storage connections -------------------------------------------------

    /// All configured storage connections (without secrets).
    pub fn remotes(&self) -> Vec<RemoteConfig> {
        self.state().config.remotes.clone()
    }

    /// Connections plus whether each is currently online.
    pub fn remote_statuses(&self) -> Vec<RemoteStatus> {
        let remotes = self.remotes();
        let backends = self.inner.backends.lock().unwrap();
        remotes
            .into_iter()
            .map(|config| RemoteStatus {
                connected: backends.contains_key(&config.id),
                config,
            })
            .collect()
    }

    /// Persist a new storage connection (secret handled by the shell).
    pub fn add_remote(
        &self,
        name: String,
        storage: S3Config,
        interval_secs: u64,
    ) -> Result<RemoteConfig> {
        let remote = RemoteConfig {
            id: random_id(),
            name: if name.trim().is_empty() {
                storage.bucket.clone()
            } else {
                name.trim().to_string()
            },
            storage,
            interval_secs,
        };
        {
            let mut state = self.state_mut();
            state.config.remotes.push(remote.clone());
            self.persist_config(&state)?;
        }
        Ok(remote)
    }

    /// Remove a connection (disconnecting it first).
    pub fn remove_remote(&self, id: &str) -> Result<()> {
        self.disconnect_remote(id);
        let mut state = self.state_mut();
        state.config.remotes.retain(|r| r.id != id);
        self.persist_config(&state)
    }

    /// Change how often one connection runs a full pass.
    pub fn set_remote_interval(&self, id: &str, secs: u64) -> Result<()> {
        let mut state = self.state_mut();
        let remote = state
            .config
            .remotes
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| CoreError::Config(format!("unknown connection: {id}")))?;
        remote.interval_secs = secs;
        self.persist_config(&state)
    }

    /// Whether any storage connection is online.
    pub fn s3_running(&self) -> bool {
        !self.inner.backends.lock().unwrap().is_empty()
    }

    /// Every online connection, in configuration order.
    fn connected_remotes(&self) -> Vec<(RemoteConfig, Arc<S3Backend>)> {
        let remotes = self.remotes();
        let backends = self.inner.backends.lock().unwrap();
        remotes
            .into_iter()
            .filter_map(|r| backends.get(&r.id).map(|b| (r, b.clone())))
            .collect()
    }

    /// Resolve a backend: a specific connection by id, or the first online
    /// one (configuration order) when unspecified.
    fn backend_for(&self, remote: Option<&str>) -> Result<Arc<S3Backend>> {
        let remotes = self.remotes();
        let backends = self.inner.backends.lock().unwrap();
        match remote {
            Some(id) => backends
                .get(id)
                .cloned()
                .ok_or_else(|| CoreError::Config("that connection is not online".into())),
            None => remotes
                .iter()
                .find_map(|r| backends.get(&r.id).cloned())
                .ok_or_else(|| CoreError::Config("no storage connection is online".into())),
        }
    }

    /// Build, verify and activate one connection with its secret.
    pub async fn connect_remote(&self, id: &str, secret: &str) -> Result<()> {
        let remote = self
            .remotes()
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| CoreError::Config(format!("unknown connection: {id}")))?;
        let cache_path = self
            .inner
            .paths
            .data_dir
            .join(format!("uploaded-{id}.json"));
        let backend = Arc::new(S3Backend::new(&remote.storage, secret, Some(cache_path))?);
        // Run the connectivity check in its own task: object_store can panic
        // on malformed configuration, and a panic here would otherwise kill
        // the Tauri command without a reply, leaving the UI stuck forever.
        let check = {
            let backend = backend.clone();
            tokio::spawn(async move { backend.check().await })
        };
        check
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("connection check failed: {e}")))??;
        self.inner
            .backends
            .lock()
            .unwrap()
            .insert(id.to_string(), backend);
        self.emit(EngineEvent::Log {
            level: "info".into(),
            message: format!("Connection '{}' online", remote.name),
        });
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        #[cfg(windows)]
        self.mount_all_on_demand().await;
        Ok(())
    }

    /// Take one connection offline (keeps its configuration).
    pub fn disconnect_remote(&self, id: &str) {
        self.inner.backends.lock().unwrap().remove(id);
        #[cfg(windows)]
        if self.inner.backends.lock().unwrap().is_empty() {
            self.inner.mounts.lock().unwrap().clear();
        }
    }

    /// Create the "SNEAKERNET_ Cloud" folder: a files-on-demand mirror of the
    /// entire bucket whose files appear as Windows Explorer placeholders and
    /// download when opened.
    #[cfg(windows)]
    pub async fn create_cloud_folder(
        &self,
        local_path: std::path::PathBuf,
    ) -> Result<FolderConfig> {
        self.backend_for(None)?;
        if self.folders().iter().any(|f| f.on_demand) {
            return Err(CoreError::Config("the cloud folder already exists".into()));
        }
        // The mirror must not overlap a synced folder's tree.
        for f in self.folders() {
            if local_path.starts_with(&f.path) || f.path.starts_with(&local_path) {
                return Err(CoreError::Config(format!(
                    "the chosen path overlaps the synced folder '{}'",
                    f.label
                )));
            }
        }

        let folder = FolderConfig {
            id: random_id(),
            label: "SNEAKERNET_ Cloud".to_string(),
            path: local_path,
            enabled: true,
            encrypted: false,
            on_demand: true,
            remotes: None,
            dev_mode: false,
            disguise_mode: false,
            exclude: Vec::new(),
            include: Vec::new(),
            backup_mode: false,
        };
        {
            let mut state = self.state_mut();
            state.config.folders.push(folder.clone());
            self.persist_config(&state)?;
        }
        self.mount_on_demand(&folder)?;
        self.refresh_on_demand().await;
        Ok(folder)
    }

    /// Register + connect the Cloud Files sync root for one folder.
    /// On-demand folders mirror the whole bucket (content root "").
    #[cfg(windows)]
    fn mount_on_demand(&self, folder: &FolderConfig) -> Result<()> {
        let backend = self.backend_for(None)?;
        let mount = crate::cloud_files::mount(
            backend,
            "",
            &folder.path,
            tokio::runtime::Handle::current(),
        )?;
        self.inner
            .mounts
            .lock()
            .unwrap()
            .insert(folder.id.clone(), mount);
        Ok(())
    }

    /// Mount every configured on-demand folder (called after S3 connects).
    #[cfg(windows)]
    pub async fn mount_all_on_demand(&self) {
        for folder in self
            .folders()
            .into_iter()
            .filter(|f| f.on_demand && f.enabled)
        {
            if self.inner.mounts.lock().unwrap().contains_key(&folder.id) {
                continue;
            }
            if let Err(e) = self.mount_on_demand(&folder) {
                self.emit(EngineEvent::Log {
                    level: "error".into(),
                    message: format!("on-demand mount of '{}' failed: {e}", folder.label),
                });
            }
        }
        self.refresh_on_demand().await;
    }

    /// Refresh placeholders of every mounted on-demand folder from the
    /// bucket listing (new remote files appear, vanished placeholders go).
    #[cfg(windows)]
    pub async fn refresh_on_demand(&self) {
        let Ok(backend) = self.backend_for(None) else {
            return;
        };
        let targets: Vec<(String, std::path::PathBuf)> = self
            .folders()
            .into_iter()
            .filter(|f| f.on_demand && f.enabled)
            .map(|f| (f.label, f.path))
            .collect();
        for (label, path) in targets {
            match crate::cloud_files::refresh_placeholders(&backend, "", &path).await {
                Ok((created, removed)) if created + removed > 0 => {
                    tracing::info!("on-demand '{label}': +{created} placeholders, -{removed}");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("on-demand refresh of '{label}' failed: {e}"),
            }
        }
    }

    /// Dehydrate all hydrated files of an on-demand folder ("free space").
    /// Returns the number of files freed.
    #[cfg(windows)]
    pub fn free_space_folder(&self, folder_id: &str) -> Result<u64> {
        let folder = self
            .folders()
            .into_iter()
            .find(|f| f.id == folder_id && f.on_demand)
            .ok_or_else(|| CoreError::Config("not an on-demand folder".into()))?;
        crate::cloud_files::free_space(&folder.path)
    }

    /// Browse one directory level of a connection's content tree (the in-app
    /// explorer). `path` is relative to `folders/`; empty = top level.
    pub async fn s3_browse(&self, remote: Option<&str>, path: &str) -> Result<S3Listing> {
        let backend = self.backend_for(remote)?;
        backend.list_dir(path).await
    }

    /// Download a single object from a connection to a local path chosen by
    /// the user (from the in-app explorer).
    pub async fn s3_download(&self, remote: Option<&str>, key: &str, dest: PathBuf) -> Result<()> {
        let backend = self.backend_for(remote)?;

        // Objects that belong to an E2E folder decrypt on the way out.
        let dec_key = match backend
            .explorer_path_of_key(key)
            .and_then(|p| p.split('/').next().map(str::to_string))
            .and_then(|label| self.folders().into_iter().find(|f| f.label == label))
        {
            Some(folder) => self.folder_enc_key(&folder.id)?,
            None => None,
        };

        let got = match dec_key {
            None => backend.download_to(key, &dest).await?,
            Some(k) => {
                let tmp = self.crypto_temp("dl");
                let got = backend.download_to(key, &tmp).await?;
                if got {
                    let res = crate::crypto::decrypt_file(&k, &tmp, &dest).await;
                    let _ = tokio::fs::remove_file(&tmp).await;
                    res?;
                }
                got
            }
        };
        if !got {
            return Err(CoreError::Config(format!("object not found: {key}")));
        }
        Ok(())
    }

    /// Map an explorer path (`<content_root>/<rest…>`) onto the local
    /// filesystem when the first segment matches a synced folder's label.
    /// Explorer operations on such paths must run locally and let the sync
    /// engine propagate them — editing the bucket directly would just be
    /// undone by the next sync pass.
    fn explorer_to_local(&self, path: &str) -> Option<(String, PathBuf)> {
        let path = path.trim_matches('/');
        let (label, rest) = match path.split_once('/') {
            Some((l, r)) => (l, Some(r)),
            None => (path, None),
        };
        let folder = self.folders().into_iter().find(|f| f.label == label)?;
        let mut p = folder.path.clone();
        if let Some(rest) = rest {
            for seg in rest.split('/').filter(|s| !s.is_empty()) {
                if seg == ".." {
                    return None;
                }
                p.push(seg);
            }
        }
        Some((folder.id, p))
    }

    /// After a local explorer operation: re-index the folder and flag the
    /// sync loop so the change pushes to every connection within seconds.
    async fn propagate_local_change(&self, folder_id: &str) -> Result<()> {
        self.reconcile_folder(folder_id)?;
        self.inner
            .dirty
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// Upload local files into an explorer directory.
    pub async fn s3_upload_files(
        &self,
        remote: Option<&str>,
        dest_dir: &str,
        sources: Vec<PathBuf>,
    ) -> Result<()> {
        if let Some((folder_id, local_dir)) = self.explorer_to_local(dest_dir) {
            tokio::fs::create_dir_all(&local_dir).await?;
            for src in &sources {
                let name = src
                    .file_name()
                    .ok_or_else(|| CoreError::Config("invalid source file".into()))?;
                tokio::fs::copy(src, local_dir.join(name)).await?;
            }
            return self.propagate_local_change(&folder_id).await;
        }

        let backend = self.backend_for(remote)?;
        for src in &sources {
            let name = src
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| CoreError::Config("invalid source file".into()))?;
            let hash = crate::index::hash_file(src)?;
            backend.put_file(dest_dir, name, &hash, src, None).await?;
        }
        Ok(())
    }

    /// Delete a file or directory shown in the explorer.
    pub async fn s3_delete_entry(
        &self,
        remote: Option<&str>,
        path: &str,
        is_dir: bool,
    ) -> Result<()> {
        let path = path.trim_matches('/');
        if let Some((folder_id, local)) = self.explorer_to_local(path) {
            if !path.contains('/') {
                return Err(CoreError::Config(
                    "this is a synced folder; remove it from the Folders view instead".into(),
                ));
            }
            if local.exists() {
                if is_dir {
                    tokio::fs::remove_dir_all(&local).await?;
                } else {
                    tokio::fs::remove_file(&local).await?;
                }
            }
            return self.propagate_local_change(&folder_id).await;
        }

        let backend = self.backend_for(remote)?;
        // Everything deleted from the explorer is parked in the version
        // history first, so it can be restored from the trash view.
        if is_dir {
            let base = format!("{}/", backend.explorer_key(""));
            for key in backend.list_keys_under(path).await? {
                if let Some(epath) = key.strip_prefix(&base) {
                    let _ = backend.snapshot_version(epath, now_ms()).await;
                }
                backend.delete_key(&key).await?;
            }
        } else {
            backend.snapshot_version(path, now_ms()).await?;
            backend.delete_key(&backend.explorer_key(path)).await?;
        }
        Ok(())
    }

    /// Stored versions of a file (newest first).
    pub async fn s3_list_versions(&self, remote: Option<&str>, path: &str) -> Result<Vec<S3File>> {
        let backend = self.backend_for(remote)?;
        backend.list_versions(path.trim_matches('/')).await
    }

    /// Deleted files (with history) in an explorer directory.
    pub async fn s3_list_trash(&self, remote: Option<&str>, dir: &str) -> Result<Vec<S3File>> {
        let backend = self.backend_for(remote)?;
        backend.list_deleted(dir.trim_matches('/')).await
    }

    /// Restore a stored version over the live object. The replaced live
    /// content (if any) is snapshotted first, so a restore is itself
    /// undoable. For paths inside synced folders the restored content is
    /// also written to the local file so sync agrees with the bucket.
    pub async fn s3_restore(
        &self,
        remote: Option<&str>,
        path: &str,
        version_key: &str,
    ) -> Result<()> {
        let path = path.trim_matches('/');
        let backend = self.backend_for(remote)?;
        backend.snapshot_version(path, now_ms()).await?;
        backend.restore_version(path, version_key).await?;

        if let Some((folder_id, local)) = self.explorer_to_local(path) {
            let dec_key = self.folder_enc_key(&folder_id)?;
            // file_path("", path) resolves to the same live key.
            if self
                .s3_fetch_file(&backend, "", path, &local, dec_key.as_ref(), None)
                .await?
            {
                self.propagate_local_change(&folder_id).await?;
            }
        }
        Ok(())
    }

    /// Rename a file or directory shown in the explorer (same directory).
    pub async fn s3_rename_entry(
        &self,
        remote: Option<&str>,
        path: &str,
        new_name: &str,
        is_dir: bool,
    ) -> Result<()> {
        let path = path.trim_matches('/');
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name.contains('/') || new_name.contains('\\') {
            return Err(CoreError::Config("invalid name".into()));
        }

        if let Some((folder_id, local)) = self.explorer_to_local(path) {
            if !path.contains('/') {
                return Err(CoreError::Config(
                    "this is a synced folder; rename its label from the Folders view".into(),
                ));
            }
            let target = local
                .parent()
                .ok_or_else(|| CoreError::Config("invalid path".into()))?
                .join(new_name);
            if target.exists() {
                return Err(CoreError::Config(
                    "a file with that name already exists".into(),
                ));
            }
            tokio::fs::rename(&local, &target).await?;
            return self.propagate_local_change(&folder_id).await;
        }

        let backend = self.backend_for(remote)?;
        let new_path = match path.rsplit_once('/') {
            Some((parent, _)) => format!("{parent}/{new_name}"),
            None => new_name.to_string(),
        };
        if is_dir {
            let old_prefix = format!("{}/", backend.explorer_key(path));
            let new_prefix = format!("{}/", backend.explorer_key(&new_path));
            for key in backend.list_keys_under(path).await? {
                if let Some(rest) = key.strip_prefix(&old_prefix) {
                    backend
                        .copy_key(&key, &format!("{new_prefix}{rest}"))
                        .await?;
                    let _ = backend
                        .snapshot_version(&format!("{path}/{rest}"), now_ms())
                        .await;
                    backend.delete_key(&key).await?;
                }
            }
        } else {
            let from = backend.explorer_key(path);
            let to = backend.explorer_key(&new_path);
            backend.copy_key(&from, &to).await?;
            backend.snapshot_version(path, now_ms()).await?;
            backend.delete_key(&from).await?;
        }
        Ok(())
    }

    /// Push this device's manifest + blobs, then pull other devices' changes,
    /// for a single folder via one storage connection.
    async fn s3_sync_folder(
        &self,
        remote_id: &str,
        backend: &Arc<S3Backend>,
        folder_id: &str,
    ) -> Result<SyncStats> {
        let root = self.folder_path(folder_id)?;
        let device = self.local_device_id();
        let folder_cfg = self.folders().into_iter().find(|f| f.id == folder_id);
        // The readable directory name this folder's contents live under in
        // the bucket (folders/<content_root>/...).
        let content_root = folder_cfg
            .as_ref()
            .map(|f| f.label.clone())
            .unwrap_or_else(|| folder_id.to_string());
        let encrypted = folder_cfg.as_ref().is_some_and(|f| f.encrypted);
        let enc_key = match self.folder_enc_key(folder_id) {
            Ok(k) => k,
            Err(_) => {
                self.emit(EngineEvent::Log {
                    level: "error".into(),
                    message: format!(
                        "folder '{content_root}' is E2E-encrypted but no key is set; skipping"
                    ),
                });
                return Ok(SyncStats::default());
            }
        };
        // --- Push: upload our manifest and any changed files, and drop
        // deleted files from the bucket so it mirrors the folder.
        let local_index = self.inner.index.list_all(folder_id)?;
        let manifest_changed = backend
            .put_index(&device, folder_id, &content_root, encrypted, &local_index)
            .await?;
        let push_key = (remote_id.to_string(), folder_id.to_string());
        let already_clean = self.inner.clean_push.lock().unwrap().contains(&push_key);
        if manifest_changed {
            self.inner.clean_push.lock().unwrap().remove(&push_key);
        }

        let backup_mode = folder_cfg.as_ref().is_some_and(|f| f.backup_mode);
        let rules = folder_cfg
            .as_ref()
            .map(build_scan_filter)
            .unwrap_or_default();

        if manifest_changed || !already_clean {
            self.s3_push_contents(
                remote_id,
                backend,
                folder_id,
                &content_root,
                &local_index,
                &enc_key,
                backup_mode,
            )
            .await?;
        }

        // --- Pull: reconcile every other device's manifest.
        let mut stats = SyncStats::default();
        let remotes = backend.list_device_indexes(folder_id, &device).await?;
        self.s3_apply_remotes(
            backend,
            folder_id,
            &root,
            &enc_key,
            remotes,
            &mut stats,
            backup_mode,
            &rules,
        )
        .await?;

        backend.save_cache();
        self.emit_sync_result("s3", folder_id, stats.clone());
        Ok(stats)
    }

    /// Upload changed files and propagate deletions for one folder.
    /// Marks the folder clean when everything succeeds.
    // Every argument is a distinct piece of per-call context; bundling them
    // into a struct would only move the same list one line up.
    #[allow(clippy::too_many_arguments)]
    async fn s3_push_contents(
        &self,
        remote_id: &str,
        backend: &Arc<S3Backend>,
        folder_id: &str,
        content_root: &str,
        local_index: &[IndexedFile],
        enc_key: &Option<[u8; 32]>,
        backup_mode: bool,
    ) -> Result<()> {
        let root = self.folder_path(folder_id)?;
        let encrypted = enc_key.is_some();
        let meta_of = move |hash: &str| {
            if encrypted {
                format!("e2e:{hash}")
            } else {
                hash.to_string()
            }
        };
        let remote_objects = backend.list_root(content_root).await?;
        let mut had_errors = false;

        // Separate live candidates from tombstones so renames can resolve
        // as server-side copies BEFORE the old objects are deleted.
        let mut tombstoned: Vec<&IndexedFile> = Vec::new();
        let mut candidates: Vec<(&IndexedFile, std::path::PathBuf)> = Vec::new();
        for f in local_index {
            if f.deleted {
                if remote_objects.contains_key(&f.rel_path) {
                    tombstoned.push(f);
                }
                continue;
            }
            let p = resolve_path(&root, &f.rel_path);
            if !p.is_file() {
                continue;
            }
            // Files that changed on disk since the last scan (mid-write
            // downloads, live autosaves) would upload bytes that don't match
            // their manifest entry — skip and let the next scan re-queue.
            let size_now = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(u64::MAX);
            if size_now != f.size {
                had_errors = true;
                continue;
            }
            let remote_size = remote_objects.get(&f.rel_path).copied();
            if backend
                .file_is_current(
                    content_root,
                    &f.rel_path,
                    &meta_of(&f.hash),
                    f.size,
                    remote_size,
                )
                .await
            {
                continue;
            }
            candidates.push((f, p));
        }

        // Renames/moves: a new path whose hash matches a tombstoned path
        // still present in the bucket copies server-side — no re-upload.
        let moved: std::collections::HashMap<&str, &str> = tombstoned
            .iter()
            .filter(|f| !f.hash.is_empty())
            .map(|f| (f.hash.as_str(), f.rel_path.as_str()))
            .collect();
        let mut to_upload: Vec<(&IndexedFile, std::path::PathBuf)> = Vec::new();
        for (f, p) in candidates {
            if !remote_objects.contains_key(&f.rel_path) {
                if let Some(old_rel) = moved.get(f.hash.as_str()) {
                    let from = backend.explorer_key(&format!("{content_root}/{old_rel}"));
                    let to = backend.explorer_key(&format!("{content_root}/{}", f.rel_path));
                    if backend.copy_key(&from, &to).await.is_ok() {
                        self.emit(EngineEvent::Log {
                            level: "info".into(),
                            message: format!(
                                "moved '{old_rel}' → '{}' server-side (no re-upload)",
                                f.rel_path
                            ),
                        });
                        continue;
                    }
                }
            }
            to_upload.push((f, p));
        }

        // Now retire tombstoned objects (skipped entirely in backup mode:
        // deletions never propagate to the bucket).
        if !backup_mode {
            for f in &tombstoned {
                let vpath = format!("{content_root}/{}", f.rel_path);
                if let Err(e) = backend.snapshot_version(&vpath, now_ms()).await {
                    tracing::warn!("trash snapshot {} failed: {e}", f.rel_path);
                }
                if let Err(e) = backend.delete_file(content_root, &f.rel_path).await {
                    tracing::warn!("bucket delete {} failed: {e}", f.rel_path);
                    had_errors = true;
                }
            }
        }

        if !to_upload.is_empty() {
            let total_bytes: u64 = to_upload.iter().map(|(f, _)| f.size).sum();
            self.emit(EngineEvent::Log {
                level: "info".into(),
                message: format!(
                    "Uploading {} file(s) ({:.1} MB) from '{content_root}'",
                    to_upload.len(),
                    total_bytes as f64 / 1_048_576.0
                ),
            });
            let upload_count = to_upload.len();
            let mut error_logs = 0u32;
            let progress = SyncProgressEmitter::new(
                self,
                folder_id,
                "s3",
                "upload",
                to_upload.len() as u64,
                total_bytes,
            );
            for (f, p) in to_upload {
                progress.start_file(&f.rel_path);
                // Park the outgoing version in the history area before
                // overwriting, so it can be restored from the app.
                if remote_objects.contains_key(&f.rel_path) {
                    let vpath = format!("{content_root}/{}", f.rel_path);
                    if let Err(e) = backend.snapshot_version(&vpath, now_ms()).await {
                        tracing::warn!("version snapshot {} failed: {e}", f.rel_path);
                    }
                }
                let upload_result = if let Some(key) = &enc_key {
                    // Seal to a scratch file, upload the ciphertext, clean up.
                    let tmp = self.crypto_temp("up");
                    let res = match crate::crypto::encrypt_file(key, &p, &tmp).await {
                        Ok(()) => {
                            backend
                                .put_file(
                                    content_root,
                                    &f.rel_path,
                                    &meta_of(&f.hash),
                                    &tmp,
                                    Some(progress.byte_fn()),
                                )
                                .await
                        }
                        Err(e) => Err(e),
                    };
                    let _ = tokio::fs::remove_file(&tmp).await;
                    res
                } else {
                    backend
                        .put_file(
                            content_root,
                            &f.rel_path,
                            &meta_of(&f.hash),
                            &p,
                            Some(progress.byte_fn()),
                        )
                        .await
                };
                if let Err(e) = upload_result {
                    tracing::warn!("upload {} failed: {e}", f.rel_path);
                    // Cap visible error events; thousands would flood the UI
                    // and native notifications.
                    if error_logs < 3 {
                        self.emit(EngineEvent::Log {
                            level: "error".into(),
                            message: format!("upload of '{}' failed: {e}", f.rel_path),
                        });
                    }
                    error_logs += 1;
                    had_errors = true;
                }
                progress.file_done();
            }
            self.emit(EngineEvent::Log {
                level: "info".into(),
                message: if had_errors {
                    format!("Upload of '{content_root}' finished with errors")
                } else {
                    format!("Upload of '{content_root}' finished: {upload_count} file(s)")
                },
            });
        }

        if !had_errors {
            self.inner
                .clean_push
                .lock()
                .unwrap()
                .insert((remote_id.to_string(), folder_id.to_string()));
        }
        Ok(())
    }

    /// Apply changed remote manifests to the local folder (the pull side).
    #[allow(clippy::too_many_arguments)]
    async fn s3_apply_remotes(
        &self,
        backend: &Arc<S3Backend>,
        folder_id: &str,
        root: &std::path::Path,
        enc_key: &Option<[u8; 32]>,
        remotes: Vec<(String, crate::transport_s3::Manifest)>,
        stats: &mut SyncStats,
        backup_mode: bool,
        rules: &crate::index::ScanFilter,
    ) -> Result<()> {
        for (peer_device, manifest) in remotes {
            let peer_root = manifest.root.clone();
            // Contents another device uploaded encrypted need our derived
            // key even if this device hasn't flagged the folder yet.
            let pull_key: Option<[u8; 32]> = if manifest.encrypted {
                match (&enc_key, self.inner.e2e.lock().unwrap().clone()) {
                    (Some(k), _) => Some(*k),
                    (None, Some(master)) => Some(crate::crypto::folder_key(&master, folder_id)),
                    (None, None) => {
                        self.emit(EngineEvent::Log {
                            level: "error".into(),
                            message: format!(
                                "'{peer_root}' is E2E-encrypted by another device; set the key in Settings"
                            ),
                        });
                        continue;
                    }
                }
            } else {
                None
            };
            // Decide everything first so download totals are known up front
            // (rel_paths are unique within one manifest, so deciding before
            // applying yields the same outcomes as interleaving).
            let mut actions = Vec::new();
            let mut dl_files = 0u64;
            let mut dl_bytes = 0u64;
            let mut name_warnings = 0u32;
            for remote in manifest.files {
                // Files created on macOS/Linux whose names Windows cannot
                // write are skipped (they retry when the peer renames them)
                // instead of erroring on every pass.
                #[cfg(windows)]
                if !remote.deleted {
                    if let Some(reason) = crate::index::windows_invalid_reason(&remote.rel_path) {
                        if name_warnings < 3 {
                            self.emit(EngineEvent::Log {
                                level: "warn".into(),
                                message: format!(
                                    "skipped '{}': name not valid on Windows ({reason}); rename it on the other device",
                                    remote.rel_path
                                ),
                            });
                        }
                        name_warnings += 1;
                        continue;
                    }
                }
                #[cfg(not(windows))]
                let _ = &mut name_warnings;
                // Local rules (excludes / selected subfolders) also govern
                // what this device pulls — otherwise the scanner would
                // tombstone what the pull just downloaded, in a loop.
                if !rules.allows(&remote.rel_path) {
                    continue;
                }
                let local = self.inner.index.get(folder_id, &remote.rel_path)?;
                let decision = decide(local.as_ref(), &remote);
                if matches!(
                    decision,
                    SyncDecision::Fetch { .. } | SyncDecision::ConflictFetch { .. }
                ) {
                    dl_files += 1;
                    dl_bytes += remote.size;
                }
                actions.push((remote, local, decision));
            }
            let progress = (dl_files > 0).then(|| {
                SyncProgressEmitter::new(self, folder_id, "s3", "download", dl_files, dl_bytes)
            });
            let byte_fn = progress.as_ref().map(|p| p.byte_fn());

            for (remote, local, decision) in actions {
                let dest = resolve_path(root, &remote.rel_path);
                match decision {
                    SyncDecision::Skip => {}
                    SyncDecision::Fetch { version } => {
                        if let Some(p) = &progress {
                            p.start_file(&remote.rel_path);
                        }
                        if self
                            .s3_fetch_file(
                                backend,
                                &peer_root,
                                &remote.rel_path,
                                &dest,
                                pull_key.as_ref(),
                                byte_fn.clone(),
                            )
                            .await?
                        {
                            self.record_present(folder_id, &remote, version)?;
                            stats.downloaded += 1;
                        }
                        if let Some(p) = &progress {
                            p.file_done();
                        }
                    }
                    SyncDecision::Delete { version } => {
                        // Backup mode: remote deletions never touch local.
                        if backup_mode {
                            continue;
                        }
                        delete_local_file(&dest)?;
                        self.record_tombstone(folder_id, &remote.rel_path, version)?;
                        stats.deleted += 1;
                    }
                    SyncDecision::ConflictFetch { version } => {
                        make_conflict_copy(root, &remote.rel_path, &peer_device)?;
                        if let Some(p) = &progress {
                            p.start_file(&remote.rel_path);
                        }
                        if self
                            .s3_fetch_file(
                                backend,
                                &peer_root,
                                &remote.rel_path,
                                &dest,
                                pull_key.as_ref(),
                                byte_fn.clone(),
                            )
                            .await?
                        {
                            self.record_present(folder_id, &remote, version)?;
                            stats.downloaded += 1;
                            stats.conflicts += 1;
                        }
                        if let Some(p) = &progress {
                            p.file_done();
                        }
                    }
                    SyncDecision::ConflictDelete { version } => {
                        if backup_mode {
                            continue;
                        }
                        make_conflict_copy(root, &remote.rel_path, &peer_device)?;
                        delete_local_file(&dest)?;
                        self.record_tombstone(folder_id, &remote.rel_path, version)?;
                        stats.deleted += 1;
                        stats.conflicts += 1;
                    }
                    SyncDecision::LocalWins { version } => {
                        if let Some(mut l) = local {
                            l.version = version;
                            l.updated_ms = now_ms();
                            self.inner.index.upsert(folder_id, &l)?;
                            stats.local_wins += 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Start the background sync loop. Every connection runs a full pass on
    /// its own interval; local changes (watcher, explorer operations) set a
    /// dirty flag that pushes to every connection within ~2 seconds.
    /// Idempotent: a second call replaces the previous loop.
    pub fn start_sync_loop(&self) {
        let engine = self.clone();
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(2));
            let mut remote_elapsed: std::collections::HashMap<String, u64> =
                std::collections::HashMap::new();
            let mut p2p_elapsed = 0u64;
            loop {
                ticker.tick().await;
                p2p_elapsed += 2;
                let dirty = engine
                    .inner
                    .dirty
                    .swap(false, std::sync::atomic::Ordering::Relaxed);
                let folders = engine.sync_folder_ids();

                if engine.p2p_running() && (dirty || p2p_elapsed >= 60) {
                    p2p_elapsed = 0;
                    engine.p2p_pass(&folders).await;
                }

                let mut any_pass = false;
                for (remote, backend) in engine.connected_remotes() {
                    let elapsed = remote_elapsed.entry(remote.id.clone()).or_insert(0);
                    *elapsed += 2;
                    let interval = if remote.interval_secs == 0 {
                        60
                    } else {
                        remote.interval_secs
                    };
                    if dirty || *elapsed >= interval {
                        *elapsed = 0;
                        any_pass = true;
                        let routed = engine.sync_folder_ids_for(&remote.id);
                        engine.s3_pass(&remote, &backend, &routed).await;
                    }
                }
                #[cfg(windows)]
                if any_pass {
                    engine.refresh_on_demand().await;
                }
                #[cfg(not(windows))]
                let _ = any_pass;
            }
        });
        if let Some(old) = self.inner.sync_task.lock().unwrap().replace(handle) {
            old.abort();
        }
    }
}

impl P2pHandler for Engine {
    fn authorize(&self, peer: &str, auth: Option<&str>, device_name: &str) -> bool {
        {
            let state = self.state();
            if state.config.peers.iter().any(|p| p.node_id == peer) {
                return true;
            }

            // A guest presents an invite token instead of the cluster secret.
            // Admitting one here only gets them in the door; which folders
            // they can actually read is decided per request further down.
            if auth.is_some_and(|a| a.starts_with(crate::identity::GUEST_PROOF_PREFIX)) {
                drop(state);
                return self.authorize_guest(peer, auth.unwrap_or_default(), device_name);
            }

            let Some(cluster) = state.identity.cluster() else {
                return false;
            };
            // The caller proves it holds the cluster secret; the proof is tied
            // to this exact pair of devices, so it cannot be replayed onwards.
            if auth != Some(cluster.proof(peer, &state.identity.node_id()).as_str()) {
                return false;
            }
        }

        // A device that proved cluster membership is one of ours: pair with it
        // so syncing also flows back the other way without manual setup.
        let label = if device_name.is_empty() {
            format!("{}…", &peer[..peer.len().min(8)])
        } else {
            device_name.to_string()
        };
        if let Err(e) = self.add_peer(peer, label.clone()) {
            tracing::warn!("could not auto-pair {label}: {e}");
        } else {
            self.emit(EngineEvent::Log {
                level: "info".into(),
                message: format!("Paired automatically with {label}"),
            });
        }
        true
    }

    fn credentials_for(&self, peer: &str) -> (Option<String>, String) {
        let state = self.state();
        let me = state.identity.node_id();
        // Someone who invited us gets the token they issued; everyone else is
        // one of our own machines and gets the cluster proof.
        let proof = match state.config.hosts.iter().find(|h| h.node_id == peer) {
            Some(host) => Some(crate::identity::guest_proof(&host.token, &me, peer)),
            None => state.identity.cluster().map(|c| c.proof(&me, peer)),
        };
        (proof, state.identity.name().to_string())
    }

    fn local_index(&self, peer: &str, folder: &str) -> Vec<IndexedFile> {
        if !self.may_read(peer, folder) {
            return Vec::new();
        }
        self.inner.index.list_all(folder).unwrap_or_default()
    }

    fn resolve_file(&self, peer: &str, folder: &str, rel_path: &str) -> Option<PathBuf> {
        if !self.may_read(peer, folder) {
            return None;
        }
        let root = self.folder_path(folder).ok()?;
        Some(resolve_path(&root, rel_path))
    }

    fn workspace_manifest_json(&self, peer: &str) -> Vec<u8> {
        let mut manifest = self.workspace_manifest();
        if let Some(allowed) = self.guest_folders(peer) {
            // Guests must not even learn that the other folders exist, and
            // the app list is workspace-wide, so it goes too.
            manifest.folders.retain(|f| allowed.contains(&f.id));
            manifest.apps.clear();
        }
        serde_json::to_vec(&manifest).unwrap_or_default()
    }
}

/// Build the scan filter for a folder from its configured rules.
fn build_scan_filter(f: &FolderConfig) -> crate::index::ScanFilter {
    let exclude = if f.exclude.iter().all(|p| p.trim().is_empty()) {
        None
    } else {
        let mut builder = globset::GlobSetBuilder::new();
        for pat in &f.exclude {
            let pat = pat.trim();
            if pat.is_empty() {
                continue;
            }
            match globset::GlobBuilder::new(pat)
                .literal_separator(false)
                .build()
            {
                Ok(glob) => {
                    builder.add(glob);
                }
                Err(e) => tracing::warn!("bad exclude pattern '{pat}': {e}"),
            }
        }
        builder.build().ok()
    };
    crate::index::ScanFilter {
        dev_mode: f.dev_mode,
        disguise_mode: f.disguise_mode,
        exclude,
        include: f.include.clone(),
    }
}

/// Make a folder label safe as a directory name on every platform.
fn sanitize_dir_name(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if (c as u32) < 0x20 => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').to_string();
    if trimmed.is_empty() {
        "folder".to_string()
    } else {
        trimmed
    }
}

/// Current Unix time in milliseconds.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Remove a local file, ignoring "not found".
fn delete_local_file(path: &std::path::Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Move the current local file out of the way to a Syncthing-style conflict
/// copy, preserving the user's data before a remote version overwrites it.
fn make_conflict_copy(root: &std::path::Path, rel_path: &str, peer: &str) -> Result<()> {
    let src = resolve_path(root, rel_path);
    if !src.is_file() {
        return Ok(());
    }
    let conflict_rel = conflict_name(rel_path, peer);
    let dst = resolve_path(root, &conflict_rel);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&src, &dst)?;
    Ok(())
}

/// Recover the original relative path from a conflict-copy path produced by
/// [`conflict_name`].
fn original_rel_from_conflict(conflict_rel: &str) -> Option<String> {
    let (dir, name) = match conflict_rel.rsplit_once('/') {
        Some((dir, name)) => (Some(dir), name),
        None => (None, conflict_rel),
    };
    let (stem, rest) = name.split_once(".sync-conflict-")?;
    let original_name = match rest.split_once('.') {
        Some((_ts_peer, ext)) => format!("{stem}.{ext}"),
        None => stem.to_string(),
    };
    Some(match dir {
        Some(dir) => format!("{dir}/{original_name}"),
        None => original_name,
    })
}

/// Build a conflict-copy relative path: `dir/name.sync-conflict-<ts>-<peer>.ext`.
fn conflict_name(rel_path: &str, peer: &str) -> String {
    let now = time::OffsetDateTime::now_utc();
    let ts = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let short: String = peer.chars().take(7).collect();
    let marker = format!("sync-conflict-{ts}-{short}");

    let (dir, name) = match rel_path.rsplit_once('/') {
        Some((dir, name)) => (Some(dir), name),
        None => (None, rel_path),
    };
    let new_name = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}.{marker}.{ext}"),
        _ => format!("{name}.{marker}"),
    };
    match dir {
        Some(dir) => format!("{dir}/{new_name}"),
        None => new_name,
    }
}

/// Generate a short, random, URL-safe identifier.
fn random_id() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 10];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    data_encoding::BASE32_NOPAD.encode(&bytes).to_lowercase()
}

/// Derive a sensible default device name from the OS hostname.
fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Sneakernet-Device".to_string())
}
