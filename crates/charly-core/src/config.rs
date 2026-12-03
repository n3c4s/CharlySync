//! Persisted application configuration and on-disk paths.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;

/// Resolved on-disk locations for a CharlySync installation.
#[derive(Debug, Clone)]
pub struct AppPaths {
    /// Root data directory (e.g. `%APPDATA%/CharlySync`).
    pub data_dir: PathBuf,
}

impl AppPaths {
    /// Build paths rooted at `data_dir`, creating the directory if needed.
    pub fn new(data_dir: impl Into<PathBuf>) -> Result<Self> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir)?;
        Ok(Self { data_dir })
    }

    /// Path to the device identity file.
    pub fn identity_file(&self) -> PathBuf {
        self.data_dir.join("identity.json")
    }

    /// Path to the application configuration file.
    pub fn config_file(&self) -> PathBuf {
        self.data_dir.join("config.json")
    }

    /// Path to the SQLite index database.
    pub fn index_db(&self) -> PathBuf {
        self.data_dir.join("index.sqlite")
    }

    /// Directory used to stage incoming/outgoing content blobs.
    pub fn blobs_dir(&self) -> PathBuf {
        self.data_dir.join("blobs")
    }
}

/// A folder selected for synchronization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderConfig {
    /// Stable identifier (must be identical across devices to link folders).
    pub id: String,
    /// User-facing label.
    pub label: String,
    /// Absolute path on this device.
    pub path: PathBuf,
    /// Whether syncing is currently enabled for this folder.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Whether contents are end-to-end encrypted in the S3 bucket.
    #[serde(default)]
    pub encrypted: bool,
    /// Files-on-demand mirror of a bucket directory (Windows Cloud Files
    /// placeholders); excluded from the regular scan/sync pipeline.
    #[serde(default)]
    pub on_demand: bool,
    /// Which storage connections this folder syncs against: `None` = all of
    /// them, `Some(ids)` = only those (an empty list = P2P/local only).
    #[serde(default)]
    pub remotes: Option<Vec<String>>,
    /// Developer mode: honor the project's .gitignore files (and always skip
    /// node_modules) so build artifacts and dependencies never sync.
    #[serde(default)]
    pub dev_mode: bool,
    /// disguise (d3) project mode: skip regenerable clutter — history
    /// autosaves, internal caches, temp, logs and crash dumps.
    #[serde(default)]
    pub disguise_mode: bool,
    /// Custom glob patterns to exclude (relative to the folder root).
    #[serde(default)]
    pub exclude: Vec<String>,
    /// When non-empty, only these subfolders sync (device-local choice).
    #[serde(default)]
    pub include: Vec<String>,
    /// Backup mode: uploads only — local (or remote) deletions never remove
    /// anything from the other side. For archives and masters.
    #[serde(default)]
    pub backup_mode: bool,
}

fn default_true() -> bool {
    true
}

fn default_provider() -> String {
    "s3".to_string()
}

/// Another device this one is paired with. Trust is anchored on the iroh
/// `NodeId`: the QUIC connection is mutually authenticated by that key, so any
/// peer in this list is allowed to sync.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerConfig {
    /// The peer's iroh `NodeId` string.
    pub node_id: String,
    /// User-facing label for the peer device.
    pub label: String,
}

/// Someone else's device, allowed to sync a named subset of folders and
/// nothing more.
///
/// A peer in [`PeerConfig`] is one of your own machines and sees everything.
/// A guest is a different person: they never learn the cluster secret, they
/// only ever see the folders listed here, and the rest of the workspace is
/// hidden from them even in discovery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestConfig {
    /// Secret handed out in the invite code. Until the invite is redeemed
    /// this is all the guest has; afterwards it still authenticates them, so
    /// revoking means deleting this entry.
    pub token: String,
    /// User-facing label, e.g. "Marta's laptop".
    pub label: String,
    /// Folder ids this guest may read. Empty means the invite grants nothing.
    #[serde(default)]
    pub folders: Vec<String>,
    /// The `NodeId` that redeemed the invite, bound on first contact so the
    /// code cannot be passed around to a third machine afterwards.
    #[serde(default)]
    pub node_id: Option<String>,
    /// Whether the guest may also push changes back. Read-only by default:
    /// sharing a folder should not mean handing over write access to it.
    #[serde(default)]
    pub writable: bool,
}

/// An invitation this device accepted from someone else, letting us sync a
/// subset of *their* workspace. The mirror image of [`GuestConfig`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostConfig {
    /// The host's `NodeId`.
    pub node_id: String,
    /// User-facing label for the host.
    pub label: String,
    /// The token we present to prove we were invited.
    pub token: String,
}

/// S3 backend configuration. The secret access key is never stored here; it
/// lives in the OS credential store and is looked up by `access_key_id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3Config {
    /// Storage provider: "s3" (default, any S3-compatible), "gcs"
    /// (Google Cloud Storage), "azure" (Blob Storage) or "webdav".
    #[serde(default = "default_provider")]
    pub provider: String,
    pub bucket: String,
    pub region: String,
    /// Optional custom endpoint (for S3-compatible providers like MinIO/R2).
    #[serde(default)]
    pub endpoint: Option<String>,
    /// Key prefix inside the bucket, e.g. "charlysync/".
    #[serde(default)]
    pub prefix: String,
    pub access_key_id: String,
    /// Whether the S3 relay is currently enabled.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Top-level, user-editable configuration persisted as JSON.
/// One configured storage connection. Several can be active at once, each
/// with its own polling cadence (e.g. a LAN NAS in real time plus a paid
/// cloud bucket every few hours).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    /// Stable identifier (also keys the credential-store secret).
    pub id: String,
    /// User-facing name, e.g. "Backblaze" or "QNAP casa".
    pub name: String,
    /// Provider + credentials + prefix.
    pub storage: S3Config,
    /// Seconds between full sync passes for this remote (0 = 60). Local
    /// changes always push within ~2s regardless.
    #[serde(default)]
    pub interval_secs: u64,
}

/// One application declared in the workspace: installable per-OS through
/// the native package manager (winget on Windows, Homebrew on macOS).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceApp {
    /// Display name, also the merge key across devices.
    pub name: String,
    #[serde(default)]
    pub winget_id: String,
    #[serde(default)]
    pub brew_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub folders: Vec<FolderConfig>,
    #[serde(default)]
    pub peers: Vec<PeerConfig>,
    /// Other people's devices, each limited to the folders listed on it.
    #[serde(default)]
    pub guests: Vec<GuestConfig>,
    /// Invitations we accepted from other people.
    #[serde(default)]
    pub hosts: Vec<HostConfig>,
    /// Legacy single-connection config; migrated into `remotes` on load.
    #[serde(default)]
    pub s3: Option<S3Config>,
    /// Active storage connections.
    #[serde(default)]
    pub remotes: Vec<RemoteConfig>,
    /// Legacy global interval; remotes now carry their own.
    #[serde(default)]
    pub sync_interval_secs: u64,
    /// Applications declared in the workspace (installed via winget/brew).
    #[serde(default)]
    pub apps: Vec<WorkspaceApp>,
    /// What kind of machine this is: "permanent" (default), "temporary"
    /// (borrowed/shared computer, meant to be abandoned) or "show" (a
    /// production server). Device-local, never part of the workspace.
    #[serde(default = "default_machine_profile")]
    pub machine_profile: String,
}

fn default_machine_profile() -> String {
    "permanent".to_string()
}

impl AppConfig {
    /// Load configuration from `path`, returning the default config when the
    /// file does not exist yet.
    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Persist configuration to `path`.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}
