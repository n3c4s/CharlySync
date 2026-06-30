//! Version vectors for causal tracking and conflict detection.
//!
//! Each device keeps a per-file counter. When a device changes a file it bumps
//! its own counter. Comparing two version vectors tells us their causal
//! relationship:
//! - one *dominates* the other  -> fast-forward, newer wins, no conflict;
//! - they are *equal*           -> same version;
//! - they are *concurrent*      -> both sides changed independently -> conflict.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A device identifier (the iroh `NodeId` string).
pub type DeviceId = String;

/// A version vector: device id -> monotonically increasing counter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VersionVector(BTreeMap<DeviceId, u64>);

impl VersionVector {
    /// An empty version vector.
    pub fn new() -> Self {
        Self(BTreeMap::new())
    }

    /// The counter recorded for `device` (0 if absent).
    pub fn get(&self, device: &str) -> u64 {
        self.0.get(device).copied().unwrap_or(0)
    }

    /// Increment `device`'s counter, recording a local change.
    pub fn increment(&mut self, device: &str) {
        let counter = self.0.entry(device.to_string()).or_insert(0);
        *counter += 1;
    }

    /// Merge `other` into `self`, taking the per-device maximum. Used after a
    /// successful fast-forward sync so the winning version subsumes the loser.
    pub fn merge(&mut self, other: &VersionVector) {
        for (device, &counter) in &other.0 {
            let entry = self.0.entry(device.clone()).or_insert(0);
            if counter > *entry {
                *entry = counter;
            }
        }
    }

    /// Whether `self` causally dominates or equals `other` (every counter in
    /// `self` is >= the corresponding counter in `other`).
    pub fn dominates(&self, other: &VersionVector) -> bool {
        other.0.iter().all(|(d, &c)| self.get(d) >= c)
    }

    /// Serialize to a compact JSON string for storage in SQLite.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Parse from the JSON produced by [`VersionVector::to_json`].
    pub fn from_json(s: &str) -> Self {
        serde_json::from_str(s).unwrap_or_default()
    }
}

impl PartialOrd for VersionVector {
    /// Returns `None` when the two vectors are concurrent (a conflict).
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let self_dom = self.dominates(other);
        let other_dom = other.dominates(self);
        match (self_dom, other_dom) {
            (true, true) => Some(Ordering::Equal),
            (true, false) => Some(Ordering::Greater),
            (false, true) => Some(Ordering::Less),
            (false, false) => None,
        }
    }
}

/// Causal relationship between two version vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Causality {
    /// The two versions are identical.
    Equal,
    /// `a` is strictly newer than `b` (fast-forward a -> b not needed).
    Newer,
    /// `a` is strictly older than `b`.
    Older,
    /// The versions diverged independently: a conflict.
    Concurrent,
}

/// Classify the relationship of `a` relative to `b`.
pub fn compare(a: &VersionVector, b: &VersionVector) -> Causality {
    match a.partial_cmp(b) {
        Some(Ordering::Equal) => Causality::Equal,
        Some(Ordering::Greater) => Causality::Newer,
        Some(Ordering::Less) => Causality::Older,
        None => Causality::Concurrent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn increment_and_compare() {
        let mut a = VersionVector::new();
        let mut b = VersionVector::new();
        assert_eq!(compare(&a, &b), Causality::Equal);

        a.increment("dev-a");
        assert_eq!(compare(&a, &b), Causality::Newer);
        assert_eq!(compare(&b, &a), Causality::Older);

        b.increment("dev-b");
        // a has dev-a=1, b has dev-b=1 -> concurrent
        assert_eq!(compare(&a, &b), Causality::Concurrent);
    }

    #[test]
    fn merge_resolves_to_dominating() {
        let mut a = VersionVector::new();
        a.increment("dev-a");
        let mut b = VersionVector::new();
        b.increment("dev-b");

        let mut merged = a.clone();
        merged.merge(&b);
        assert!(merged.dominates(&a));
        assert!(merged.dominates(&b));
        assert_eq!(compare(&merged, &a), Causality::Newer);
    }

    #[test]
    fn json_roundtrip() {
        let mut a = VersionVector::new();
        a.increment("dev-a");
        a.increment("dev-a");
        a.increment("dev-b");
        let restored = VersionVector::from_json(&a.to_json());
        assert_eq!(a, restored);
        assert_eq!(restored.get("dev-a"), 2);
    }
}
