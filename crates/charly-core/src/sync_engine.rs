//! Reconciliation logic: deciding what to do with a remote file given the
//! local state, using version vectors for causal comparison and last-writer
//! wins (with conflict copies) to resolve true conflicts.
//!
//! This module is pure and deterministic so it can be unit-tested exhaustively.
//! The async application of these decisions (fetching bytes, writing files,
//! creating conflict copies, updating the index) lives in the engine.

use crate::index::IndexedFile;
use crate::versioning::{compare, Causality, VersionVector};

/// What the engine should do for one remote file relative to local state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncDecision {
    /// Local already has this version (or newer): nothing to do.
    Skip,
    /// Remote cleanly supersedes local: download the file and record `version`.
    Fetch { version: VersionVector },
    /// Remote cleanly supersedes local with a deletion: remove the local file
    /// and record a tombstone with `version`.
    Delete { version: VersionVector },
    /// Concurrent change, remote wins: preserve the local file as a conflict
    /// copy, then download remote and record the merged `version`.
    ConflictFetch { version: VersionVector },
    /// Concurrent change, remote wins with a deletion: preserve the local file
    /// as a conflict copy, then delete it and record the merged tombstone.
    ConflictDelete { version: VersionVector },
    /// Concurrent change, local wins: keep the local file but bump its version
    /// (the merge of both) so it propagates and dominates the remote.
    LocalWins { version: VersionVector },
}

/// Merge two version vectors into one that dominates both.
fn merged(a: &VersionVector, b: &VersionVector) -> VersionVector {
    let mut out = a.clone();
    out.merge(b);
    out
}

/// Deterministic, symmetric tie-breaker for concurrent edits: the most recently
/// modified side wins; ties are broken by content hash so both devices reach
/// the same verdict from the same data.
fn remote_wins(local: &IndexedFile, remote: &IndexedFile) -> bool {
    (remote.updated_ms, remote.hash.as_str()) > (local.updated_ms, local.hash.as_str())
}

/// Decide what to do with `remote` given the optional `local` entry.
pub fn decide(local: Option<&IndexedFile>, remote: &IndexedFile) -> SyncDecision {
    let Some(local) = local else {
        // We have never seen this path.
        return if remote.deleted {
            // A tombstone for a file we never had: just record it.
            SyncDecision::Delete {
                version: remote.version.clone(),
            }
        } else {
            SyncDecision::Fetch {
                version: remote.version.clone(),
            }
        };
    };

    // Two tombstones never conflict.
    if local.deleted && remote.deleted {
        return SyncDecision::Skip;
    }

    match compare(&remote.version, &local.version) {
        // Local is already at or ahead of remote.
        Causality::Equal | Causality::Older => SyncDecision::Skip,
        // Remote strictly newer: clean fast-forward.
        Causality::Newer => {
            if remote.deleted {
                SyncDecision::Delete {
                    version: remote.version.clone(),
                }
            } else if !local.deleted && local.hash == remote.hash {
                // Same content already on disk; just adopt the newer version.
                SyncDecision::LocalWins {
                    version: merged(&local.version, &remote.version),
                }
            } else {
                SyncDecision::Fetch {
                    version: remote.version.clone(),
                }
            }
        }
        // True conflict: resolve by last-writer-wins, preserving the loser.
        Causality::Concurrent => {
            let version = merged(&local.version, &remote.version);
            // Identical content on both sides (e.g. the same folder copied to
            // two machines before linking): no download, no conflict copy —
            // just adopt the merged version.
            if !local.deleted && !remote.deleted && local.hash == remote.hash {
                return SyncDecision::LocalWins { version };
            }
            if remote_wins(local, remote) {
                if remote.deleted {
                    SyncDecision::ConflictDelete { version }
                } else {
                    SyncDecision::ConflictFetch { version }
                }
            } else {
                SyncDecision::LocalWins { version }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(device: &str, bumps: u64, hash: &str, mtime: i64, deleted: bool) -> IndexedFile {
        let mut version = VersionVector::new();
        for _ in 0..bumps {
            version.increment(device);
        }
        IndexedFile {
            rel_path: "f.txt".into(),
            size: hash.len() as u64,
            mtime_ms: mtime,
            hash: hash.into(),
            deleted,
            version,
            updated_ms: mtime,
        }
    }

    #[test]
    fn new_remote_file_is_fetched() {
        let remote = file("b", 1, "x", 10, false);
        assert!(matches!(decide(None, &remote), SyncDecision::Fetch { .. }));
    }

    #[test]
    fn older_remote_is_skipped() {
        let mut local = file("a", 2, "x", 10, false);
        local.version.merge(&file("b", 1, "x", 5, false).version);
        let remote = file("b", 1, "x", 5, false);
        assert_eq!(decide(Some(&local), &remote), SyncDecision::Skip);
    }

    #[test]
    fn newer_remote_is_fetched() {
        // local: a=1 ; remote: a=1,b=1 (dominates) with different content
        let local = file("a", 1, "old", 10, false);
        let mut remote = file("a", 1, "new", 20, false);
        remote.version.increment("b");
        assert!(matches!(
            decide(Some(&local), &remote),
            SyncDecision::Fetch { .. }
        ));
    }

    #[test]
    fn newer_remote_deletion_deletes_local() {
        let local = file("a", 1, "old", 10, false);
        let mut remote = file("a", 1, "", 20, true);
        remote.version.increment("b");
        assert!(matches!(
            decide(Some(&local), &remote),
            SyncDecision::Delete { .. }
        ));
    }

    #[test]
    fn concurrent_remote_newer_wins_with_conflict_copy() {
        // local: a=1 (mtime 10) ; remote: b=1 (mtime 20) -> concurrent, remote newer
        let local = file("a", 1, "localcontent", 10, false);
        let remote = file("b", 1, "remotecontent", 20, false);
        match decide(Some(&local), &remote) {
            SyncDecision::ConflictFetch { version } => {
                assert!(version.dominates(&local.version));
                assert!(version.dominates(&remote.version));
            }
            other => panic!("expected ConflictFetch, got {other:?}"),
        }
    }

    #[test]
    fn concurrent_local_newer_keeps_local() {
        let local = file("a", 1, "localcontent", 30, false);
        let remote = file("b", 1, "remotecontent", 20, false);
        match decide(Some(&local), &remote) {
            SyncDecision::LocalWins { version } => {
                assert!(version.dominates(&remote.version));
            }
            other => panic!("expected LocalWins, got {other:?}"),
        }
    }

    #[test]
    fn concurrent_identical_content_merges_without_fetch() {
        let local = file("a", 1, "same", 10, false);
        let remote = file("b", 1, "same", 20, false);
        match decide(Some(&local), &remote) {
            SyncDecision::LocalWins { version } => {
                assert!(version.dominates(&local.version));
                assert!(version.dominates(&remote.version));
            }
            other => panic!("expected LocalWins, got {other:?}"),
        }
    }

    #[test]
    fn double_tombstone_is_skipped() {
        let local = file("a", 1, "", 10, true);
        let remote = file("b", 1, "", 20, true);
        assert_eq!(decide(Some(&local), &remote), SyncDecision::Skip);
    }
}
