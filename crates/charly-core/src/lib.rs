//! charly-core
//!
//! Pure (Tauri-independent) synchronization engine for CharlySync.
//!
//! The crate is split into focused modules:
//! - [`identity`]: per-device keypair (ed25519) and the shared cluster secret.
//! - [`index`]: scanning synced folders and persisting a file index in SQLite.
//! - [`watcher`]: real-time filesystem change notifications.
//! - [`versioning`]: per-file version vectors used for conflict detection.
//! - [`sync_engine`]: orchestrates diffing indexes and applying changes.
//! - [`transport`]: P2P (iroh) and S3 (object_store) transports.

pub mod cloud_files;
pub mod config;
pub mod crypto;
pub mod engine;
pub mod error;
pub mod identity;
pub mod index;
pub mod sync_engine;
pub mod transport_p2p;
pub mod transport_s3;
pub mod versioning;
pub mod watcher;

pub use config::{
    AppConfig, AppPaths, FolderConfig, GuestConfig, HostConfig, PeerConfig, RemoteConfig, S3Config,
    WorkspaceApp,
};
pub use engine::{
    ConflictEntry, DeviceInfo, DiscoveredFolder, Engine, EngineEvent, FolderStatus, RemoteStatus,
    SyncStats, WorkspaceFolder,
};
pub use error::{CoreError, Result};
pub use identity::{ClusterSecret, DeviceIdentity};
pub use index::{FolderStats, IndexedFile, ReconcileSummary};
pub use sync_engine::{decide, SyncDecision};
pub use transport_s3::{S3File, S3Listing};

/// Library version, surfaced to the UI as a sanity check that the
/// Rust core is wired up correctly.
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
