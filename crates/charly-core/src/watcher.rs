//! Real-time filesystem watching with debouncing.
//!
//! Wraps `notify-debouncer-full` to watch every enabled folder root. Raw OS
//! events are coalesced over a short window and mapped back to the folder id
//! they belong to, then handed to a caller-supplied callback which typically
//! triggers an index reconcile.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};

use crate::error::{CoreError, Result};

/// Debounce window: wait this long after the last change before reporting.
const DEBOUNCE: Duration = Duration::from_millis(800);

/// A folder root to watch, paired with its stable id.
#[derive(Debug, Clone)]
pub struct WatchTarget {
    pub folder_id: String,
    pub root: PathBuf,
}

/// Keeps the watcher alive. Dropping it stops watching.
pub struct WatchHandle {
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

/// Start watching all `targets`. Whenever debounced activity is detected in a
/// folder, `on_change` is invoked with that folder's id (deduplicated per
/// batch). The callback runs on the watcher's background thread.
pub fn watch_folders<F>(targets: Vec<WatchTarget>, on_change: F) -> Result<WatchHandle>
where
    F: Fn(String) + Send + 'static,
{
    // Canonicalize roots so we can match event paths by prefix reliably.
    let roots: Vec<(String, PathBuf)> = targets
        .into_iter()
        .map(|t| {
            let canon = t.root.canonicalize().unwrap_or(t.root.clone());
            (t.folder_id, canon)
        })
        .collect();

    let roots_for_handler = roots.clone();
    let mut debouncer =
        new_debouncer(
            DEBOUNCE,
            None,
            move |result: DebounceEventResult| match result {
                Ok(events) => {
                    let mut hit: BTreeSet<String> = BTreeSet::new();
                    for event in events {
                        for path in &event.paths {
                            for (folder_id, root) in &roots_for_handler {
                                if path.starts_with(root) {
                                    hit.insert(folder_id.clone());
                                }
                            }
                        }
                    }
                    for folder_id in hit {
                        on_change(folder_id);
                    }
                }
                Err(errors) => {
                    for e in errors {
                        tracing::warn!("watch error: {e}");
                    }
                }
            },
        )
        .map_err(|e| CoreError::Watch(e.to_string()))?;

    for (_id, root) in &roots {
        debouncer
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| CoreError::Watch(e.to_string()))?;
    }

    Ok(WatchHandle {
        _debouncer: debouncer,
    })
}
