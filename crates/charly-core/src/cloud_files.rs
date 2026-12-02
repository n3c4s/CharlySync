//! Files-on-demand via the Windows Cloud Files API (the same mechanism
//! OneDrive uses).
//!
//! An *on-demand folder* is a local mirror of a bucket directory
//! (`folders/<name>/`): every remote file appears in Windows Explorer as a
//! placeholder that hydrates (downloads) transparently when opened, and can
//! be dehydrated again to free disk space. On-demand folders are mirrors,
//! not sync sources — the regular scan/watch/sync pipeline skips them, so a
//! placeholder tree can never trigger a mass download or propagate deletions
//! to the bucket.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cloud_filter::error::{CResult, CloudErrorKind};
use cloud_filter::filter::{info, ticket, Request, SyncFilter};
use cloud_filter::metadata::Metadata;
use cloud_filter::placeholder_file::PlaceholderFile;
use cloud_filter::root::{
    Connection, HydrationType, PopulationType, SecurityId, Session, SyncRootId, SyncRootIdBuilder,
    SyncRootInfo,
};
use cloud_filter::utility::WriteAt;

use crate::error::{CoreError, Result};
use crate::transport_s3::S3Backend;

/// Placeholder writes must be aligned to 4096 bytes except the final chunk.
const WRITE_CHUNK: usize = 1024 * 1024;

/// FILE_ATTRIBUTE flags marking cloud placeholders that are not hydrated.
/// Files carrying any of these must never be read by the indexer — reading
/// one triggers a download.
const PLACEHOLDER_ATTRS: u32 = 0x1000 /* OFFLINE */
    | 0x40000 /* RECALL_ON_OPEN */
    | 0x400000 /* RECALL_ON_DATA_ACCESS */;

/// Whether a file's Windows attributes mark it as a non-hydrated placeholder.
pub fn is_dehydrated_placeholder(attributes: u32) -> bool {
    attributes & PLACEHOLDER_ATTRS != 0
}

/// A mounted on-demand folder. Dropping it disconnects the filter (the sync
/// root registration stays, so remounting on next launch is cheap).
pub struct OnDemandMount {
    _connection: Connection<S3Filter>,
    sync_root_id: SyncRootId,
    local_root: PathBuf,
}

// The connection key is a plain handle; the filter itself is Send + Sync.
unsafe impl Send for OnDemandMount {}

impl OnDemandMount {
    /// Permanently unregister this mount's sync root (placeholders left on
    /// disk become ordinary dead files and are removed by the caller).
    pub fn unregister(self) -> Result<()> {
        drop(self._connection);
        self.sync_root_id
            .unregister()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("unregister sync root: {e}")))
    }

    pub fn local_root(&self) -> &Path {
        &self.local_root
    }
}

/// Hydration provider: streams objects from the bucket into placeholders.
pub struct S3Filter {
    backend: Arc<S3Backend>,
    /// Bucket directory (under `folders/`) this mount mirrors.
    content_root: String,
    local_root: PathBuf,
    rt: tokio::runtime::Handle,
}

impl S3Filter {
    /// Bucket-relative path of a local placeholder.
    fn rel_of(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.local_root).ok()?;
        let s = rel.to_string_lossy().replace('\\', "/");
        (!s.is_empty()).then_some(s)
    }
}

impl SyncFilter for S3Filter {
    fn fetch_data(
        &self,
        request: Request,
        ticket: ticket::FetchData,
        _info: info::FetchData,
    ) -> CResult<()> {
        let Some(rel) = self.rel_of(&request.path()) else {
            return Err(CloudErrorKind::InvalidRequest);
        };
        let total = request.file_size();
        tracing::info!("hydrating {rel} ({total} bytes)");

        // v1 hydrates the whole file: bucket objects are stored plain, so we
        // stream and write aligned chunks as they arrive (offsets must be
        // 4096-aligned except the final write).
        let backend = self.backend.clone();
        let content_root = self.content_root.clone();
        let result: Result<()> = self.rt.block_on(async {
            let mut offset: u64 = 0;
            let mut pending: Vec<u8> = Vec::with_capacity(WRITE_CHUNK);
            {
                let mut sink = |chunk: &[u8]| -> Result<()> {
                    pending.extend_from_slice(chunk);
                    while pending.len() >= WRITE_CHUNK {
                        let rest = pending.split_off(WRITE_CHUNK);
                        ticket
                            .write_at(&pending, offset)
                            .map_err(|e| CoreError::Other(anyhow::anyhow!("write_at: {e}")))?;
                        offset += pending.len() as u64;
                        let _ = ticket.report_progress(total, offset);
                        pending = rest;
                    }
                    Ok(())
                };
                backend.stream_file(&content_root, &rel, &mut sink).await?;
            }
            if !pending.is_empty() {
                ticket
                    .write_at(&pending, offset)
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("write_at: {e}")))?;
                offset += pending.len() as u64;
            }
            let _ = ticket.report_progress(total, offset);
            Ok(())
        });

        result.map_err(|e| {
            tracing::warn!("hydration of {rel} failed: {e}");
            CloudErrorKind::NetworkUnavailable
        })
    }
}

/// Register (if needed) and connect the sync root for an on-demand folder.
pub fn mount(
    backend: Arc<S3Backend>,
    content_root: &str,
    local_root: &Path,
    rt: tokio::runtime::Handle,
) -> Result<OnDemandMount> {
    fn map_err(ctx: &str, e: impl std::fmt::Display) -> CoreError {
        CoreError::Other(anyhow::anyhow!("{ctx}: {e}"))
    }

    std::fs::create_dir_all(local_root)?;

    let account = if content_root.is_empty() { "cloud" } else { content_root };
    let display = if content_root.is_empty() {
        "SNEAKERNET_ Cloud".to_string()
    } else {
        format!("SNEAKERNET_ — {content_root}")
    };
    let sync_root_id = SyncRootIdBuilder::new("SneakernetSync")
        .user_security_id(
            SecurityId::current_user().map_err(|e| map_err("security id", e))?,
        )
        .account_name(account)
        .build();

    if !sync_root_id
        .is_registered()
        .map_err(|e| map_err("is_registered", e))?
    {
        // Windows refuses to register a sync root without an icon resource;
        // point it at our own executable's embedded icon.
        let icon = std::env::current_exe()
            .map(|p| format!("{},0", p.display()))
            .unwrap_or_else(|_| "%SystemRoot%\\system32\\imageres.dll,-1043".to_string());
        let mut info = SyncRootInfo::default()
            .with_display_name(display)
            .with_hydration_type(HydrationType::Full)
            .with_population_type(PopulationType::AlwaysFull)
            .with_version("1")
            .with_path(local_root)
            .map_err(|e| map_err("sync root path", e))?;
        info.set_icon(icon);
        sync_root_id
            .register(info)
            .map_err(|e| map_err("register sync root", e))?;
    }

    let filter = S3Filter {
        backend,
        content_root: content_root.to_string(),
        local_root: local_root.to_path_buf(),
        rt,
    };
    let connection = Session::new()
        .connect(local_root, filter)
        .map_err(|e| map_err("connect filter", e))?;

    Ok(OnDemandMount {
        _connection: connection,
        sync_root_id,
        local_root: local_root.to_path_buf(),
    })
}

/// Create placeholders for every bucket file missing locally, and remove
/// dehydrated placeholders whose remote object no longer exists. Never
/// touches hydrated files. Returns (created, removed).
pub async fn refresh_placeholders(
    backend: &S3Backend,
    content_root: &str,
    local_root: &Path,
) -> Result<(u64, u64)> {
    let remote = backend.list_root(content_root).await?;
    let mut created = 0u64;

    for (rel, size) in &remote {
        let local = join_rel(local_root, rel);
        if local.exists() {
            continue;
        }
        let (parent, name) = match (local.parent(), local.file_name()) {
            (Some(p), Some(n)) => (p.to_path_buf(), PathBuf::from(n)),
            _ => continue,
        };
        std::fs::create_dir_all(&parent)?;
        // Windows requires a non-empty file identity blob on every
        // placeholder (0x8007017C otherwise); we use the bucket-relative
        // path, which is also what hydration resolves from.
        if let Err(e) = PlaceholderFile::new(&name)
            .metadata(Metadata::file().size(*size))
            .mark_in_sync()
            .blob(rel.as_bytes().to_vec())
            .create::<&Path>(&parent)
        {
            tracing::warn!("placeholder {rel} failed: {e}");
        } else {
            created += 1;
        }
    }

    // Prune placeholders (never hydrated content) for vanished objects.
    let mut removed = 0u64;
    for entry in walkdir::WalkDir::new(local_root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let attrs = std::os::windows::fs::MetadataExt::file_attributes(
            &match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            },
        );
        if !is_dehydrated_placeholder(attrs) {
            continue;
        }
        let rel = match entry.path().strip_prefix(local_root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        if !remote.contains_key(&rel) {
            if std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    Ok((created, removed))
}

/// Dehydrate every hydrated file under the mount, freeing local disk.
/// Returns the number of files dehydrated.
pub fn free_space(local_root: &Path) -> Result<u64> {
    use cloud_filter::ext::FileExt;

    let mut freed = 0u64;
    for entry in walkdir::WalkDir::new(local_root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let attrs = match entry.metadata() {
            Ok(m) => std::os::windows::fs::MetadataExt::file_attributes(&m),
            Err(_) => continue,
        };
        if is_dehydrated_placeholder(attrs) {
            continue; // already cloud-only
        }
        match std::fs::File::open(entry.path()) {
            Ok(file) => {
                if file.dehydrate(..).is_ok() {
                    freed += 1;
                } else {
                    tracing::debug!("dehydrate skipped: {}", entry.path().display());
                }
            }
            Err(_) => continue,
        }
    }
    Ok(freed)
}

fn join_rel(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for seg in rel.split('/').filter(|s| !s.is_empty() && *s != "..") {
        p.push(seg);
    }
    p
}
