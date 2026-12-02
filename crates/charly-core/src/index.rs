//! Folder scanning and the local SQLite-backed file index.
//!
//! The index records, per synced folder, one row per relative file path with
//! its size, modification time, BLAKE3 content hash, a tombstone flag for
//! deletions, and a version vector used by the sync engine.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::versioning::VersionVector;

/// Read buffer size for streaming hash computation (1 MiB).
const HASH_CHUNK: usize = 1024 * 1024;

/// Filesystem metadata for a single file, independent of the index.
#[derive(Debug, Clone)]
pub struct FileMeta {
    /// Forward-slash normalized path relative to the folder root.
    pub rel_path: String,
    pub size: u64,
    pub mtime_ms: i64,
    /// BLAKE3 content hash, hex-encoded.
    pub hash: String,
}

/// A row stored in the index for a file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexedFile {
    pub rel_path: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub hash: String,
    pub deleted: bool,
    pub version: VersionVector,
    pub updated_ms: i64,
}

/// Summary of what changed during a reconcile pass.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReconcileSummary {
    pub added: u64,
    pub modified: u64,
    pub deleted: u64,
    pub unchanged: u64,
}

impl ReconcileSummary {
    /// Whether anything actually changed.
    pub fn has_changes(&self) -> bool {
        self.added > 0 || self.modified > 0 || self.deleted > 0
    }
}

/// Aggregate status for a folder, surfaced to the UI.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FolderStats {
    pub file_count: u64,
    pub total_bytes: u64,
}

/// The SQLite-backed index. Cheap to share behind an `Arc`; all access is
/// serialized through an internal mutex.
pub struct IndexDb {
    conn: Mutex<Connection>,
}

impl IndexDb {
    /// Open (or create) the index database at `path` and ensure the schema.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Open an in-memory index (used in tests).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn init(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS files (
                folder_id  TEXT NOT NULL,
                rel_path   TEXT NOT NULL,
                size       INTEGER NOT NULL,
                mtime_ms   INTEGER NOT NULL,
                hash       TEXT NOT NULL,
                deleted    INTEGER NOT NULL DEFAULT 0,
                version    TEXT NOT NULL DEFAULT '{}',
                updated_ms INTEGER NOT NULL,
                PRIMARY KEY (folder_id, rel_path)
             );",
        )?;
        Ok(())
    }

    /// Fetch a single indexed file, if present.
    pub fn get(&self, folder_id: &str, rel_path: &str) -> Result<Option<IndexedFile>> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT rel_path, size, mtime_ms, hash, deleted, version, updated_ms
                 FROM files WHERE folder_id = ?1 AND rel_path = ?2",
                params![folder_id, rel_path],
                Self::map_row,
            )
            .optional()?;
        Ok(row)
    }

    /// List all non-deleted files for a folder.
    pub fn list_present(&self, folder_id: &str) -> Result<Vec<IndexedFile>> {
        self.query_list(folder_id, false)
    }

    /// List every row for a folder, including tombstones.
    pub fn list_all(&self, folder_id: &str) -> Result<Vec<IndexedFile>> {
        self.query_list(folder_id, true)
    }

    fn query_list(&self, folder_id: &str, include_deleted: bool) -> Result<Vec<IndexedFile>> {
        let conn = self.conn.lock().unwrap();
        let sql = if include_deleted {
            "SELECT rel_path, size, mtime_ms, hash, deleted, version, updated_ms
             FROM files WHERE folder_id = ?1"
        } else {
            "SELECT rel_path, size, mtime_ms, hash, deleted, version, updated_ms
             FROM files WHERE folder_id = ?1 AND deleted = 0"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![folder_id], Self::map_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Aggregate stats for present (non-deleted) files.
    pub fn stats(&self, folder_id: &str) -> Result<FolderStats> {
        let conn = self.conn.lock().unwrap();
        let (count, bytes): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(size), 0)
             FROM files WHERE folder_id = ?1 AND deleted = 0",
            params![folder_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(FolderStats {
            file_count: count as u64,
            total_bytes: bytes as u64,
        })
    }

    /// Erase every row (used by "leave this computer"). The database file
    /// stays (it is open) but holds nothing afterwards.
    pub fn wipe(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM files", [])?;
        conn.execute_batch("VACUUM;")?;
        Ok(())
    }

    /// Insert or update a file row.
    pub fn upsert(&self, folder_id: &str, file: &IndexedFile) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO files
                (folder_id, rel_path, size, mtime_ms, hash, deleted, version, updated_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(folder_id, rel_path) DO UPDATE SET
                size = excluded.size,
                mtime_ms = excluded.mtime_ms,
                hash = excluded.hash,
                deleted = excluded.deleted,
                version = excluded.version,
                updated_ms = excluded.updated_ms",
            params![
                folder_id,
                file.rel_path,
                file.size as i64,
                file.mtime_ms,
                file.hash,
                file.deleted as i64,
                file.version.to_json(),
                file.updated_ms,
            ],
        )?;
        Ok(())
    }

    fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<IndexedFile> {
        let size: i64 = row.get(1)?;
        let deleted: i64 = row.get(4)?;
        let version_json: String = row.get(5)?;
        Ok(IndexedFile {
            rel_path: row.get(0)?,
            size: size as u64,
            mtime_ms: row.get(2)?,
            hash: row.get(3)?,
            deleted: deleted != 0,
            version: VersionVector::from_json(&version_json),
            updated_ms: row.get(6)?,
        })
    }

    /// Scan `root` from disk and reconcile the index, bumping the version
    /// counter for `local_device` on every detected change. Returns a summary.
    pub fn reconcile_folder(
        &self,
        folder_id: &str,
        root: impl AsRef<Path>,
        local_device: &str,
        filter: &ScanFilter,
    ) -> Result<ReconcileSummary> {
        let root = root.as_ref();
        let mut summary = ReconcileSummary::default();
        let now = now_ms();

        // Snapshot the current index for quick lookups.
        let existing: HashMap<String, IndexedFile> = self
            .list_all(folder_id)?
            .into_iter()
            .map(|f| (f.rel_path.clone(), f))
            .collect();

        let mut seen: HashMap<String, ()> = HashMap::new();

        for meta in scan_folder(root, filter)? {
            seen.insert(meta.rel_path.clone(), ());
            match existing.get(&meta.rel_path) {
                Some(prev) if !prev.deleted && prev.hash == meta.hash => {
                    summary.unchanged += 1;
                }
                Some(prev) => {
                    // Modified or resurrected.
                    let mut version = prev.version.clone();
                    version.increment(local_device);
                    self.upsert(
                        folder_id,
                        &IndexedFile {
                            rel_path: meta.rel_path,
                            size: meta.size,
                            mtime_ms: meta.mtime_ms,
                            hash: meta.hash,
                            deleted: false,
                            version,
                            updated_ms: now,
                        },
                    )?;
                    summary.modified += 1;
                }
                None => {
                    let mut version = VersionVector::new();
                    version.increment(local_device);
                    self.upsert(
                        folder_id,
                        &IndexedFile {
                            rel_path: meta.rel_path,
                            size: meta.size,
                            mtime_ms: meta.mtime_ms,
                            hash: meta.hash,
                            deleted: false,
                            version,
                            updated_ms: now,
                        },
                    )?;
                    summary.added += 1;
                }
            }
        }

        // Anything present in the index but missing on disk is a deletion.
        for (rel_path, prev) in &existing {
            if prev.deleted || seen.contains_key(rel_path) {
                continue;
            }
            let mut version = prev.version.clone();
            version.increment(local_device);
            self.upsert(
                folder_id,
                &IndexedFile {
                    rel_path: rel_path.clone(),
                    size: prev.size,
                    mtime_ms: now,
                    // Keep the last content hash: it lets the push detect
                    // renames/moves and resolve them with a server-side copy.
                    hash: prev.hash.clone(),
                    deleted: true,
                    version,
                    updated_ms: now,
                },
            )?;
            summary.deleted += 1;
        }

        Ok(summary)
    }
}

/// Per-folder scan filters chosen by the user.
#[derive(Debug, Clone, Default)]
pub struct ScanFilter {
    /// Honor the project's .gitignore files and always skip node_modules.
    pub dev_mode: bool,
    /// Skip disguise (d3) regenerable files: history autosaves, caches,
    /// temp, logs and crash dumps. The .d3 project and media stay synced.
    pub disguise_mode: bool,
    /// Custom exclusion globs, matched against the forward-slash rel path.
    pub exclude: Option<globset::GlobSet>,
    /// When non-empty, only these subtrees participate.
    pub include: Vec<String>,
}

impl ScanFilter {
    /// Whether a relative path passes the custom exclude/include rules.
    pub fn allows(&self, rel_path: &str) -> bool {
        if let Some(set) = &self.exclude {
            if set.is_match(rel_path) {
                return false;
            }
        }
        if !self.include.is_empty() {
            let inside = self.include.iter().any(|p| {
                let p = p.trim_matches('/');
                !p.is_empty() && (rel_path == p || rel_path.starts_with(&format!("{p}/")))
            });
            if !inside {
                return false;
            }
        }
        true
    }
}

/// Walk `root` recursively and return metadata (including content hash) for
/// every regular file. Symlinks are not followed.
pub fn scan_folder(root: impl AsRef<Path>, filter: &ScanFilter) -> Result<Vec<FileMeta>> {
    let root = root.as_ref();
    let mut out = Vec::new();

    // The `ignore` walker gives us exact .gitignore semantics (nested files,
    // negations) when dev mode asks for them; otherwise it behaves like a
    // plain recursive walk.
    let mut builder = ignore::WalkBuilder::new(root);
    builder
        .follow_links(false)
        .hidden(false)
        .ignore(false)
        .git_global(false)
        .git_ignore(filter.dev_mode)
        .git_exclude(filter.dev_mode)
        .parents(filter.dev_mode)
        .require_git(false);

    for entry in builder.build() {
        let entry = entry.map_err(|e| CoreError::Watch(e.to_string()))?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        if is_ignored(path) {
            continue;
        }
        if filter.dev_mode && has_dir_component(path, &["node_modules"]) {
            continue;
        }
        if filter.disguise_mode && is_disguise_junk(root, path) {
            continue;
        }
        // Never read cloud placeholders (OneDrive, our own on-demand
        // mounts…): hashing one would trigger its download.
        #[cfg(windows)]
        {
            if let Ok(meta) = entry.metadata() {
                let attrs = std::os::windows::fs::MetadataExt::file_attributes(&meta);
                if crate::cloud_files::is_dehydrated_placeholder(attrs) {
                    continue;
                }
            }
        }
        let rel_path = match relative_path(root, path) {
            Some(p) => p,
            None => continue,
        };
        if !filter.allows(&rel_path) {
            continue;
        }
        let metadata = entry
            .metadata()
            .map_err(|e| CoreError::Watch(e.to_string()))?;
        let size = metadata.len();
        let mtime_ms = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let hash = hash_file(path)?;
        out.push(FileMeta {
            rel_path,
            size,
            mtime_ms,
            hash,
        });
    }

    Ok(out)
}

/// Compute the BLAKE3 hash of a file, streaming it in chunks.
pub fn hash_file(path: impl AsRef<Path>) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; HASH_CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Whether any directory component of `path` matches one of `names`
/// (case-insensitive).
fn has_dir_component(path: &Path, names: &[&str]) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_lowercase();
        names.iter().any(|n| s == *n)
    })
}

/// Regenerable clutter inside a disguise (d3) project folder: autosave
/// history, internal caches/thumbnails, temp, logs and crash dumps. The
/// project .d3 files and the objects/ media library are kept.
fn is_disguise_junk(root: &Path, path: &Path) -> bool {
    let rel = match path.strip_prefix(root) {
        Ok(r) => r,
        Err(_) => path,
    };
    if has_dir_component(
        rel,
        &[
            "history",
            "internal",
            "temp",
            "logs",
            "diagnostics",
            "crashdumps",
        ],
    ) {
        return true;
    }
    path.extension()
        .map(|e| {
            let e = e.to_string_lossy().to_lowercase();
            e == "d3bak" || e == "dmp"
        })
        .unwrap_or(false)
}

/// Whether a path should be excluded from syncing (temp/sync artifacts and
/// in-progress files that churn constantly and would waste bandwidth).
fn is_ignored(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s == ".charlysync" || s == ".git" || s == "$RECYCLE.BIN" || s == "System Volume Information"
    }) || path
        .file_name()
        .map(|n| {
            let n = n.to_string_lossy();
            let lower = n.to_lowercase();
            n.contains(".sync-conflict-")
                || n.ends_with(".charlytmp")
                // Browser/download managers' partial files.
                || lower.ends_with(".crdownload")
                || lower.ends_with(".part")
                || lower.ends_with(".partial")
                || lower.ends_with(".download")
                // Office/editor lock and swap files.
                || n.starts_with("~$")
                || lower.ends_with(".swp")
                || lower.ends_with(".tmp")
                // Windows shell metadata.
                || lower == "desktop.ini"
                || lower == "thumbs.db"
        })
        .unwrap_or(false)
}

/// Build a forward-slash relative path from `root` to `path`, normalized to
/// Unicode NFC so the same visible name indexes identically on macOS (which
/// stores NFD) and Windows — otherwise accented names ping-pong between OSes
/// as two different files.
fn relative_path(root: &Path, path: &Path) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        let part: String = comp.as_os_str().to_string_lossy().nfc().collect();
        parts.push(part);
    }
    Some(parts.join("/"))
}

/// Why a relative path cannot exist on Windows, if it can't: forbidden
/// characters, reserved device names, or trailing dots/spaces. Used to skip
/// (with a visible warning) files created on macOS/Linux that Windows would
/// fail to write, instead of erroring on every pass.
pub fn windows_invalid_reason(rel_path: &str) -> Option<String> {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    for segment in rel_path.split('/') {
        if let Some(bad) = segment.chars().find(|c| {
            matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') || (*c as u32) < 0x20
        }) {
            return Some(format!("'{segment}' contains '{bad}'"));
        }
        if segment.ends_with(' ') || segment.ends_with('.') {
            return Some(format!("'{segment}' ends with a space or dot"));
        }
        let stem = segment.split('.').next().unwrap_or(segment).to_uppercase();
        if RESERVED.contains(&stem.as_str()) {
            return Some(format!("'{segment}' is a reserved Windows name"));
        }
    }
    None
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// A fingerprint of one folder's index.
///
/// Two devices whose digests match hold identical index state, so a sync pass
/// between them can be skipped without transferring the index at all. Rows are
/// sorted first so the digest does not depend on database row order.
pub fn index_digest(files: &[IndexedFile]) -> String {
    let mut rows: Vec<&IndexedFile> = files.iter().collect();
    rows.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    let mut hasher = blake3::Hasher::new();
    for f in rows {
        hasher.update(f.rel_path.as_bytes());
        hasher.update(&[f.deleted as u8]);
        hasher.update(f.hash.as_bytes());
        hasher.update(&f.size.to_le_bytes());
        hasher.update(f.version.to_json().as_bytes());
        hasher.update(&[0]); // field separator
    }
    hasher.finalize().to_hex().to_string()
}

/// Resolve a relative index path back to an absolute path under `root`.
pub fn resolve_path(root: &Path, rel_path: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in rel_path.split('/') {
        p.push(part);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconcile_detects_add_modify_delete() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let db = IndexDb::open_in_memory().unwrap();
        let folder = "f1";
        let device = "dev-a";

        std::fs::write(root.join("a.txt"), b"hello").unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/b.txt"), b"world").unwrap();

        let s = db
            .reconcile_folder(folder, root, device, &ScanFilter::default())
            .unwrap();
        assert_eq!(s.added, 2);
        assert_eq!(db.stats(folder).unwrap().file_count, 2);

        // Modify one file.
        std::fs::write(root.join("a.txt"), b"hello again").unwrap();
        let s = db
            .reconcile_folder(folder, root, device, &ScanFilter::default())
            .unwrap();
        assert_eq!(s.modified, 1);
        assert_eq!(s.unchanged, 1);

        // Delete one file.
        std::fs::remove_file(root.join("sub/b.txt")).unwrap();
        let s = db
            .reconcile_folder(folder, root, device, &ScanFilter::default())
            .unwrap();
        assert_eq!(s.deleted, 1);
        assert_eq!(db.stats(folder).unwrap().file_count, 1);

        // The deleted entry survives as a tombstone with a bumped version.
        let tomb = db.get(folder, "sub/b.txt").unwrap().unwrap();
        assert!(tomb.deleted);
        assert_eq!(tomb.version.get(device), 2);
    }

    #[test]
    fn flags_windows_invalid_names() {
        assert!(windows_invalid_reason("video: v2.mov").is_some());
        assert!(windows_invalid_reason("a/b?.txt").is_some());
        assert!(windows_invalid_reason("dir/CON.txt").is_some());
        assert!(windows_invalid_reason("dir/trailing. ").is_some());
        assert!(windows_invalid_reason("normal/cancion-e2e_ñ.mp3").is_none());
        assert!(windows_invalid_reason("01_Show/kg_tour.d3").is_none());
    }

    #[test]
    fn ignores_conflict_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("keep.txt"), b"x").unwrap();
        std::fs::write(root.join("note.sync-conflict-20260101.txt"), b"y").unwrap();
        let metas = scan_folder(root, &ScanFilter::default()).unwrap();
        assert_eq!(metas.len(), 1);
        assert_eq!(metas[0].rel_path, "keep.txt");
    }
}
