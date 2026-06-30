//! S3 (and S3-compatible) transport: an always-on relay peer.
//!
//! Because two laptops are rarely online at the same moment, a shared bucket
//! acts as a permanent rendezvous. Each device uploads, per folder, its own
//! index manifest and the content blobs (addressed by BLAKE3 hash, so they are
//! deduplicated across devices and folders). When syncing, a device reads every
//! *other* device's manifest, reconciles it with the same version-vector logic
//! used for P2P, and pulls any blobs it is missing.
//!
//! Bucket layout (under the configured prefix):
//! ```text
//! <prefix>/devices/<device_id>/<folder_id>.json   # that device's index
//! <prefix>/blobs/<blake3-hex>                      # content-addressed blobs
//! ```

use std::path::Path as FsPath;
use std::sync::Arc;

use futures_lite::StreamExt;
use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};

use crate::config::S3Config;
use crate::error::{CoreError, Result};
use crate::index::IndexedFile;

/// A handle to the configured object store plus the key prefix.
pub struct S3Backend {
    store: Arc<dyn ObjectStore>,
    prefix: String,
}

fn map_err(context: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::Other(anyhow::anyhow!("s3 {context}: {e}"))
}

impl S3Backend {
    /// Build an S3 backend from configuration and the secret access key
    /// (which is supplied separately, never persisted in the config file).
    pub fn new(cfg: &S3Config, secret_access_key: &str) -> Result<Self> {
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(&cfg.bucket)
            .with_region(&cfg.region)
            .with_access_key_id(&cfg.access_key_id)
            .with_secret_access_key(secret_access_key);

        if let Some(endpoint) = &cfg.endpoint {
            builder = builder.with_endpoint(endpoint.clone());
            if endpoint.starts_with("http://") {
                builder = builder.with_allow_http(true);
            }
        }

        let store = builder.build().map_err(|e| map_err("build", e))?;
        Ok(Self {
            store: Arc::new(store),
            prefix: cfg.prefix.trim_matches('/').to_string(),
        })
    }

    fn join(&self, parts: &[&str]) -> ObjPath {
        let mut segments: Vec<&str> = Vec::new();
        if !self.prefix.is_empty() {
            segments.extend(self.prefix.split('/').filter(|s| !s.is_empty()));
        }
        segments.extend(parts.iter().copied());
        ObjPath::from(segments.join("/"))
    }

    fn index_path(&self, device_id: &str, folder_id: &str) -> ObjPath {
        self.join(&["devices", device_id, &format!("{folder_id}.json")])
    }

    fn blob_path(&self, hash: &str) -> ObjPath {
        self.join(&["blobs", hash])
    }

    /// Verify connectivity and credentials with a cheap list call.
    pub async fn check(&self) -> Result<()> {
        let prefix = self.join(&["devices"]);
        let mut stream = self.store.list(Some(&prefix));
        // Pull at most one entry; an auth/connectivity error surfaces here.
        match stream.next().await {
            Some(Err(e)) => Err(map_err("check", e)),
            _ => Ok(()),
        }
    }

    /// Upload this device's index manifest for a folder.
    pub async fn put_index(
        &self,
        device_id: &str,
        folder_id: &str,
        files: &[IndexedFile],
    ) -> Result<()> {
        let body = serde_json::to_vec(files)?;
        let payload = PutPayload::from(body);
        self.store
            .put(&self.index_path(device_id, folder_id), payload)
            .await
            .map_err(|e| map_err("put_index", e))?;
        Ok(())
    }

    /// Read every *other* device's index manifest for a folder.
    pub async fn list_device_indexes(
        &self,
        folder_id: &str,
        exclude_device: &str,
    ) -> Result<Vec<(String, Vec<IndexedFile>)>> {
        let prefix = self.join(&["devices"]);
        let suffix = format!("/{folder_id}.json");

        let mut paths: Vec<ObjPath> = Vec::new();
        let mut stream = self.store.list(Some(&prefix));
        while let Some(meta) = stream.next().await {
            let meta = meta.map_err(|e| map_err("list", e))?;
            let loc = meta.location.as_ref();
            if loc.ends_with(&suffix) && !loc.contains(&format!("/devices/{exclude_device}/")) {
                paths.push(meta.location);
            }
        }

        let mut out = Vec::new();
        for path in paths {
            let device_id = device_id_from_index_path(path.as_ref()).unwrap_or_default();
            if device_id == exclude_device {
                continue;
            }
            let res = self.store.get(&path).await.map_err(|e| map_err("get", e))?;
            let bytes = res.bytes().await.map_err(|e| map_err("read", e))?;
            let files: Vec<IndexedFile> = serde_json::from_slice(&bytes)?;
            out.push((device_id, files));
        }
        Ok(out)
    }

    /// Whether a blob already exists in the bucket.
    pub async fn blob_exists(&self, hash: &str) -> Result<bool> {
        match self.store.head(&self.blob_path(hash)).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(e) => Err(map_err("head", e)),
        }
    }

    /// Upload a file's contents as a content-addressed blob (skips if present).
    pub async fn put_blob_from_file(&self, hash: &str, path: &FsPath) -> Result<()> {
        if self.blob_exists(hash).await? {
            return Ok(());
        }
        let data = tokio::fs::read(path).await?;
        let payload = PutPayload::from(data);
        self.store
            .put(&self.blob_path(hash), payload)
            .await
            .map_err(|e| map_err("put_blob", e))?;
        Ok(())
    }

    /// Download a blob into `dest` (atomically). Returns `false` if absent.
    pub async fn get_blob_to_file(&self, hash: &str, dest: &FsPath) -> Result<bool> {
        let res = match self.store.get(&self.blob_path(hash)).await {
            Ok(r) => r,
            Err(object_store::Error::NotFound { .. }) => return Ok(false),
            Err(e) => return Err(map_err("get_blob", e)),
        };
        let bytes = res.bytes().await.map_err(|e| map_err("read_blob", e))?;
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let tmp = dest.with_extension("charlytmp");
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, dest).await?;
        Ok(true)
    }
}

/// Extract the `<device_id>` from `.../devices/<device_id>/<folder>.json`.
fn device_id_from_index_path(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let idx = parts.iter().position(|&p| p == "devices")?;
    parts.get(idx + 1).map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_device_id_from_path() {
        assert_eq!(
            device_id_from_index_path("charlysync/devices/abc123/folder1.json").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            device_id_from_index_path("devices/xyz/f.json").as_deref(),
            Some("xyz")
        );
        assert_eq!(device_id_from_index_path("nope/file.json"), None);
    }
}
