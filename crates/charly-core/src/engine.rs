//! The runtime engine: the single handle the application drives.
//!
//! The engine owns the device identity, persisted configuration, the SQLite
//! file index, the filesystem watchers, and an event bus the UI subscribes to.
//! Later steps grow it with the P2P/S3 transports behind this same handle.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::config::{AppConfig, AppPaths, FolderConfig, PeerConfig, S3Config};
use crate::error::{CoreError, Result};
use crate::identity::DeviceIdentity;
use crate::index::{resolve_path, FolderStats, IndexDb, IndexedFile, ReconcileSummary};
use crate::sync_engine::{decide, SyncDecision};
use crate::transport_p2p::{P2pHandler, P2pNode, PeerConnection};
use crate::transport_s3::S3Backend;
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
    s3: Mutex<Option<Arc<S3Backend>>>,
    sync_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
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
}

impl Engine {
    /// Initialize the engine rooted at `data_dir`, loading or creating the
    /// device identity, configuration, and index database.
    pub fn load(data_dir: impl Into<std::path::PathBuf>) -> Result<Self> {
        let paths = AppPaths::new(data_dir)?;

        let default_name = default_device_name();
        let identity = DeviceIdentity::load_or_create(paths.identity_file(), default_name)?;
        let config = AppConfig::load_or_default(paths.config_file())?;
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
                s3: Mutex::new(None),
                sync_task: Mutex::new(None),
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
        let mut out = Vec::with_capacity(folders.len());
        for config in folders {
            let stats = self.inner.index.stats(&config.id)?;
            out.push(FolderStatus { config, stats });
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
    pub fn remove_folder(&self, id: &str) -> Result<()> {
        {
            let mut state = self.state_mut();
            state.config.folders.retain(|f| f.id != id);
            self.persist_config(&state)?;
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
                let original_rel =
                    original_rel_from_conflict(&conflict_rel).unwrap_or_else(|| conflict_rel.clone());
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
        let summary = self
            .inner
            .index
            .reconcile_folder(folder_id, &root, &device)?;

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
            if !folder.enabled {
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
            .filter(|f| f.enabled && f.path.exists())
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
        crate::transport_p2p::connect_via(&endpoint, node_id).await
    }

    // ---- Synchronization ----------------------------------------------------

    /// Pull a single folder from a single peer, applying the version-vector
    /// reconciliation decisions (including conflict copies).
    pub async fn pull_folder_from_peer(&self, peer: &str, folder_id: &str) -> Result<SyncStats> {
        let root = self.folder_path(folder_id)?;
        let conn = self.connect_peer(peer).await?;
        let remote_index = conn.fetch_index(folder_id).await?;
        let mut stats = SyncStats::default();

        for remote in remote_index {
            let local = self.inner.index.get(folder_id, &remote.rel_path)?;
            let dest = resolve_path(&root, &remote.rel_path);

            match decide(local.as_ref(), &remote) {
                SyncDecision::Skip => {}
                SyncDecision::Fetch { version } => {
                    if conn.fetch_file(folder_id, &remote.rel_path, &dest).await? {
                        self.record_present(folder_id, &remote, version)?;
                        stats.downloaded += 1;
                    }
                }
                SyncDecision::Delete { version } => {
                    delete_local_file(&dest)?;
                    self.record_tombstone(folder_id, &remote.rel_path, version)?;
                    stats.deleted += 1;
                }
                SyncDecision::ConflictFetch { version } => {
                    make_conflict_copy(&root, &remote.rel_path, peer)?;
                    if conn.fetch_file(folder_id, &remote.rel_path, &dest).await? {
                        self.record_present(folder_id, &remote, version)?;
                        stats.downloaded += 1;
                        stats.conflicts += 1;
                    }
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

        Ok(stats)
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

    /// Run a full synchronization pass: pull from every P2P peer, then sync via
    /// the S3 relay if configured.
    pub async fn sync_once(&self) -> Result<()> {
        let folders: Vec<String> = self
            .folders()
            .into_iter()
            .filter(|f| f.enabled)
            .map(|f| f.id)
            .collect();

        if self.p2p_running() {
            let peers = self.peers();
            for peer in &peers {
                for folder_id in &folders {
                    match self.pull_folder_from_peer(&peer.node_id, folder_id).await {
                        Ok(stats) => self.emit_sync_result(&peer.node_id, folder_id, stats),
                        Err(e) => tracing::warn!("sync from {} failed: {e}", peer.label),
                    }
                }
            }
        }

        if self.s3_running() {
            for folder_id in &folders {
                if let Err(e) = self.s3_sync_folder(folder_id).await {
                    tracing::warn!("s3 sync of {folder_id} failed: {e}");
                }
            }
        }

        Ok(())
    }

    // ---- S3 relay -----------------------------------------------------------

    /// The persisted S3 configuration (without the secret key).
    pub fn s3_config(&self) -> Option<S3Config> {
        self.state().config.s3.clone()
    }

    /// Persist (or clear) the S3 configuration.
    pub fn set_s3_config(&self, cfg: Option<S3Config>) -> Result<()> {
        let mut state = self.state_mut();
        state.config.s3 = cfg;
        self.persist_config(&state)
    }

    /// Whether the S3 backend is currently active.
    pub fn s3_running(&self) -> bool {
        self.inner.s3.lock().unwrap().is_some()
    }

    /// Build and activate the S3 backend using the stored config plus the
    /// provided secret access key. Verifies connectivity before activating.
    pub async fn configure_s3(&self, secret_access_key: &str) -> Result<()> {
        let cfg = self
            .s3_config()
            .ok_or_else(|| CoreError::Config("no S3 configuration set".into()))?;
        let backend = S3Backend::new(&cfg, secret_access_key)?;
        backend.check().await?;
        *self.inner.s3.lock().unwrap() = Some(Arc::new(backend));
        self.emit(EngineEvent::Log {
            level: "info".into(),
            message: format!("S3 relay online: bucket {}", cfg.bucket),
        });
        Ok(())
    }

    /// Deactivate the S3 backend.
    pub fn disable_s3(&self) {
        *self.inner.s3.lock().unwrap() = None;
    }

    fn s3_backend(&self) -> Option<Arc<S3Backend>> {
        self.inner.s3.lock().unwrap().clone()
    }

    /// Push this device's manifest + blobs, then pull other devices' changes,
    /// for a single folder via the S3 relay.
    async fn s3_sync_folder(&self, folder_id: &str) -> Result<SyncStats> {
        let backend = match self.s3_backend() {
            Some(b) => b,
            None => return Ok(SyncStats::default()),
        };
        let root = self.folder_path(folder_id)?;
        let device = self.local_device_id();

        // --- Push: upload our manifest and any missing blobs.
        let local_index = self.inner.index.list_all(folder_id)?;
        backend.put_index(&device, folder_id, &local_index).await?;
        for f in &local_index {
            if f.deleted {
                continue;
            }
            let p = resolve_path(&root, &f.rel_path);
            if p.is_file() {
                if let Err(e) = backend.put_blob_from_file(&f.hash, &p).await {
                    tracing::warn!("upload blob {} failed: {e}", f.hash);
                }
            }
        }

        // --- Pull: reconcile every other device's manifest.
        let mut stats = SyncStats::default();
        let remotes = backend.list_device_indexes(folder_id, &device).await?;
        for (peer_device, files) in remotes {
            for remote in files {
                let local = self.inner.index.get(folder_id, &remote.rel_path)?;
                let dest = resolve_path(&root, &remote.rel_path);
                match decide(local.as_ref(), &remote) {
                    SyncDecision::Skip => {}
                    SyncDecision::Fetch { version } => {
                        if backend.get_blob_to_file(&remote.hash, &dest).await? {
                            self.record_present(folder_id, &remote, version)?;
                            stats.downloaded += 1;
                        }
                    }
                    SyncDecision::Delete { version } => {
                        delete_local_file(&dest)?;
                        self.record_tombstone(folder_id, &remote.rel_path, version)?;
                        stats.deleted += 1;
                    }
                    SyncDecision::ConflictFetch { version } => {
                        make_conflict_copy(&root, &remote.rel_path, &peer_device)?;
                        if backend.get_blob_to_file(&remote.hash, &dest).await? {
                            self.record_present(folder_id, &remote, version)?;
                            stats.downloaded += 1;
                            stats.conflicts += 1;
                        }
                    }
                    SyncDecision::ConflictDelete { version } => {
                        make_conflict_copy(&root, &remote.rel_path, &peer_device)?;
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

        self.emit_sync_result("s3", folder_id, stats.clone());
        Ok(stats)
    }

    /// Start a background loop that pulls from peers every `interval_secs`.
    /// Idempotent: a second call replaces the previous loop.
    pub fn start_sync_loop(&self, interval_secs: u64) {
        let engine = self.clone();
        let handle = tokio::spawn(async move {
            let mut ticker =
                tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(2)));
            loop {
                ticker.tick().await;
                if let Err(e) = engine.sync_once().await {
                    tracing::warn!("sync_once failed: {e}");
                }
            }
        });
        if let Some(old) = self.inner.sync_task.lock().unwrap().replace(handle) {
            old.abort();
        }
    }
}

impl P2pHandler for Engine {
    fn local_index(&self, folder: &str) -> Vec<IndexedFile> {
        self.inner.index.list_all(folder).unwrap_or_default()
    }

    fn resolve_file(&self, folder: &str, rel_path: &str) -> Option<PathBuf> {
        let root = self.folder_path(folder).ok()?;
        Some(resolve_path(&root, rel_path))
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
        .unwrap_or_else(|| "BlackpixelSync-Device".to_string())
}
