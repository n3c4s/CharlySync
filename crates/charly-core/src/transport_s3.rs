//! S3 (and S3-compatible) transport: an always-on relay peer.
//!
//! Because two laptops are rarely online at the same moment, a shared bucket
//! acts as a permanent rendezvous. Each device uploads, per folder, its own
//! index manifest and the file contents. When syncing, a device reads every
//! *other* device's manifest, reconciles it with the same version-vector logic
//! used for P2P, and pulls any files it is missing.
//!
//! Files are stored under their real, human-readable paths so the bucket can
//! be browsed and downloaded from directly (Backblaze web UI, Cyberduck, any
//! S3 client) without CharlySync installed.
//!
//! Bucket layout (under the configured prefix):
//! ```text
//! <prefix>/devices/<device_id>/<folder_id>.json    # that device's manifest
//! <prefix>/folders/<folder_label>/<relative/path>  # actual file contents
//! ```
//!
//! Each object carries an `x-amz-meta-blake3` attribute with the content hash
//! so unchanged files are never re-uploaded.

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::{Arc, Mutex};

use futures_lite::StreamExt;
use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjPath;
use object_store::{
    Attribute, Attributes, GetOptions, MultipartUpload, ObjectStore, ObjectStoreExt, PutOptions,
    PutPayload,
};
use serde::{Deserialize, Serialize};

use crate::config::S3Config;
use crate::error::{CoreError, Result};
use crate::index::IndexedFile;

/// Object metadata key carrying the BLAKE3 hash of the uploaded content.
const HASH_META_KEY: &str = "blake3";

/// Callback invoked with the number of bytes just transferred, so the engine
/// can surface live progress (speed / ETA) to the UI.
pub type ByteProgress = Arc<dyn Fn(u64) + Send + Sync>;

/// Files at or above this size upload via multipart so progress can be
/// reported per part instead of only when the whole file lands.
const MULTIPART_THRESHOLD: u64 = 32 * 1024 * 1024;
/// Multipart part size (Backblaze/S3 require >= 5 MiB per part).
const PART_SIZE: usize = 8 * 1024 * 1024;

/// How many old versions of a file to keep in the `versions/` area.
const MAX_VERSIONS: usize = 10;

/// A device's per-folder manifest as stored in the bucket. `root` names the
/// content directory (under `folders/`) where that device uploaded the files,
/// so peers know where to fetch from even if their local labels differ.
#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub root: String,
    /// Whether this device uploaded the folder's contents E2E-encrypted.
    #[serde(default)]
    pub encrypted: bool,
    pub files: Vec<IndexedFile>,
}

/// One file entry when browsing the bucket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3File {
    pub name: String,
    /// Full object key (usable with [`S3Backend::download_to`]).
    pub key: String,
    pub size: u64,
    pub modified_ms: i64,
}

/// One directory level when browsing the bucket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct S3Listing {
    /// The browsed path, relative to the content root (`""` = top level).
    pub path: String,
    /// Sub-directory names at this level.
    pub dirs: Vec<String>,
    /// Files at this level.
    pub files: Vec<S3File>,
}

/// Minimum interval between version snapshots of the same file, so files
/// that churn (autosaves, live project files) don't spam the history area.
const SNAPSHOT_COOLDOWN_MS: i64 = 10 * 60 * 1000;

/// A handle to the configured object store plus the key prefix.
pub struct S3Backend {
    store: Arc<dyn ObjectStore>,
    prefix: String,
    /// Cache of object key -> BLAKE3 hash confirmed present in the bucket,
    /// so sync passes skip network checks for unchanged files. Persisted to
    /// `cache_path` so app restarts don't re-verify (HEAD) every file —
    /// those checks are billed as download transactions by providers.
    uploaded: Mutex<HashMap<String, String>>,
    cache_path: Option<std::path::PathBuf>,
    /// Whether the provider stores custom object metadata (the blake3
    /// stamp). WebDAV does not; it falls back to cache + size checks.
    supports_metadata: bool,
    /// Cache of manifest path -> hash of the last body we pushed.
    pushed_manifests: Mutex<HashMap<String, String>>,
    /// Cache of manifest path -> etag last seen, so unchanged manifests are
    /// not re-downloaded on every pull pass.
    manifest_etags: Mutex<HashMap<String, String>>,
    /// Per-path timestamp of the last version snapshot (cooldown).
    last_snapshot: Mutex<HashMap<String, i64>>,
    /// Hash of the last workspace manifest pushed this session.
    pushed_workspace: Mutex<Option<String>>,
}

fn map_err(context: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::Other(anyhow::anyhow!("s3 {context}: {e}"))
}

impl S3Backend {
    /// Build an S3 backend from configuration and the secret access key
    /// (which is supplied separately, never persisted in the config file).
    pub fn new(
        cfg: &S3Config,
        secret_access_key: &str,
        cache_path: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        // The default 30s per-request timeout kills large uploads (multi-MB
        // manifests, 15-32MB single-put files) on slow uplinks; give
        // requests room while keeping connects snappy.
        let client_options = object_store::ClientOptions::new()
            .with_timeout(std::time::Duration::from_secs(15 * 60))
            .with_connect_timeout(std::time::Duration::from_secs(10));
        // The default retry policy (10 tries over 3 minutes) makes a bad
        // endpoint block for minutes; fail within ~30s instead.
        let retry = object_store::RetryConfig {
            max_retries: 3,
            retry_timeout: std::time::Duration::from_secs(30),
            ..Default::default()
        };

        let (store, supports_metadata): (Arc<dyn ObjectStore>, bool) = match cfg.provider.as_str() {
            "gcs" => {
                // `access_key_id` holds the path to the service-account JSON
                // (empty = application default credentials).
                let mut builder = object_store::gcp::GoogleCloudStorageBuilder::new()
                    .with_bucket_name(&cfg.bucket)
                    .with_retry(retry)
                    .with_client_options(client_options);
                if !cfg.access_key_id.trim().is_empty() {
                    builder = builder.with_service_account_path(cfg.access_key_id.trim());
                }
                (
                    Arc::new(builder.build().map_err(|e| map_err("build gcs", e))?),
                    true,
                )
            }
            "azure" => {
                // `access_key_id` = storage account, secret = access key,
                // bucket = container.
                let builder = object_store::azure::MicrosoftAzureBuilder::new()
                    .with_container_name(&cfg.bucket)
                    .with_account(&cfg.access_key_id)
                    .with_access_key(secret_access_key)
                    .with_retry(retry)
                    .with_client_options(client_options);
                (
                    Arc::new(builder.build().map_err(|e| map_err("build azure", e))?),
                    true,
                )
            }
            "webdav" => {
                // `endpoint` = base URL; basic auth goes in the URL userinfo.
                let raw = cfg
                    .endpoint
                    .clone()
                    .unwrap_or_default()
                    .trim()
                    .trim_end_matches('/')
                    .to_string();
                if raw.is_empty() {
                    return Err(CoreError::Config("WebDAV needs a URL".into()));
                }
                let with_scheme = if raw.starts_with("http://") || raw.starts_with("https://") {
                    raw
                } else {
                    format!("https://{raw}")
                };
                let url = if cfg.access_key_id.trim().is_empty() {
                    with_scheme
                } else {
                    let (scheme, rest) = with_scheme.split_once("://").unwrap_or(("https", ""));
                    format!(
                        "{scheme}://{}:{}@{rest}",
                        cfg.access_key_id.trim(),
                        secret_access_key
                    )
                };
                let builder = object_store::http::HttpBuilder::new()
                    .with_url(url)
                    .with_retry(retry)
                    .with_client_options(client_options.with_allow_http(true));
                // WebDAV has no custom-metadata support; uploads are trusted
                // via the persistent local cache and size comparison instead.
                (
                    Arc::new(builder.build().map_err(|e| map_err("build webdav", e))?),
                    false,
                )
            }
            _ => {
                let mut builder = AmazonS3Builder::new()
                    .with_bucket_name(&cfg.bucket)
                    .with_region(&cfg.region)
                    .with_access_key_id(&cfg.access_key_id)
                    .with_secret_access_key(secret_access_key)
                    .with_retry(retry)
                    .with_client_options(client_options);

                if let Some(endpoint) = &cfg.endpoint {
                    // object_store panics deep inside request signing when the
                    // endpoint has no scheme, so normalize instead.
                    let endpoint = endpoint.trim().trim_end_matches('/');
                    let endpoint =
                        if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
                            endpoint.to_string()
                        } else {
                            format!("https://{endpoint}")
                        };
                    if endpoint.starts_with("http://") {
                        builder = builder.with_allow_http(true);
                    }
                    builder = builder.with_endpoint(endpoint);
                }
                (
                    Arc::new(builder.build().map_err(|e| map_err("build", e))?),
                    true,
                )
            }
        };

        let mut backend = Self::with_store(store, &cfg.prefix);
        backend.supports_metadata = supports_metadata;
        backend.cache_path = cache_path;
        if let Some(path) = &backend.cache_path {
            if let Ok(raw) = std::fs::read_to_string(path) {
                if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw) {
                    *backend.uploaded.lock().unwrap() = map;
                }
            }
        }
        Ok(backend)
    }

    /// Persist the uploaded-state cache so the next launch trusts it instead
    /// of re-verifying every object over the network.
    pub fn save_cache(&self) {
        let Some(path) = &self.cache_path else { return };
        let map = self.uploaded.lock().unwrap().clone();
        if let Ok(body) = serde_json::to_vec(&map) {
            let _ = std::fs::write(path, body);
        }
    }

    /// Build a backend over an arbitrary object store (used in tests).
    pub fn with_store(store: Arc<dyn ObjectStore>, prefix: &str) -> Self {
        Self {
            store,
            prefix: prefix.trim_matches('/').to_string(),
            uploaded: Mutex::new(HashMap::new()),
            cache_path: None,
            supports_metadata: true,
            pushed_manifests: Mutex::new(HashMap::new()),
            manifest_etags: Mutex::new(HashMap::new()),
            last_snapshot: Mutex::new(HashMap::new()),
            pushed_workspace: Mutex::new(None),
        }
    }

    /// Publish the device-independent workspace manifest (folder list with
    /// filters/flags, no absolute paths) so a fresh machine can adopt the
    /// whole workspace in one step. Skips the upload when unchanged.
    pub async fn put_workspace(&self, body: &[u8]) -> Result<()> {
        let hash = blake3::hash(body).to_hex().to_string();
        if self.pushed_workspace.lock().unwrap().as_deref() == Some(&hash) {
            return Ok(());
        }
        let path = self.join(&["workspace.json"]);
        self.store
            .put(&path, PutPayload::from(body.to_vec()))
            .await
            .map_err(|e| map_err("put_workspace", e))?;
        *self.pushed_workspace.lock().unwrap() = Some(hash);
        Ok(())
    }

    /// Fetch the workspace manifest, if this connection has one.
    pub async fn get_workspace(&self) -> Result<Option<Vec<u8>>> {
        let path = self.join(&["workspace.json"]);
        match self.store.get(&path).await {
            Ok(res) => Ok(Some(
                res.bytes()
                    .await
                    .map_err(|e| map_err("read_workspace", e))?
                    .to_vec(),
            )),
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(map_err("get_workspace", e)),
        }
    }

    fn join(&self, parts: &[&str]) -> ObjPath {
        let mut segments: Vec<&str> = Vec::new();
        if !self.prefix.is_empty() {
            segments.extend(self.prefix.split('/').filter(|s| !s.is_empty()));
        }
        for part in parts {
            segments.extend(part.split('/').filter(|s| !s.is_empty()));
        }
        ObjPath::from(segments.join("/"))
    }

    fn index_path(&self, device_id: &str, folder_id: &str) -> ObjPath {
        self.join(&["devices", device_id, &format!("{folder_id}.json")])
    }

    /// Object key for a file's content, under its readable path.
    fn file_path(&self, root: &str, rel_path: &str) -> ObjPath {
        self.join(&["folders", root, rel_path])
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

    /// Upload this device's index manifest for a folder. Skips the request
    /// when the manifest is identical to the last one pushed this session;
    /// returns whether an upload actually happened (`false` = unchanged).
    pub async fn put_index(
        &self,
        device_id: &str,
        folder_id: &str,
        root: &str,
        encrypted: bool,
        files: &[IndexedFile],
    ) -> Result<bool> {
        let manifest = Manifest {
            version: 2,
            root: root.to_string(),
            encrypted,
            files: files.to_vec(),
        };
        let body = serde_json::to_vec(&manifest)?;
        let body_hash = blake3::hash(&body).to_hex().to_string();
        let path = self.index_path(device_id, folder_id);

        if self.pushed_manifests.lock().unwrap().get(path.as_ref()) == Some(&body_hash) {
            return Ok(false);
        }
        self.store
            .put(&path, PutPayload::from(body))
            .await
            .map_err(|e| map_err("put_index", e))?;
        self.pushed_manifests
            .lock()
            .unwrap()
            .insert(path.as_ref().to_string(), body_hash);
        Ok(true)
    }

    /// Read every *other* device's manifest for a folder that has CHANGED
    /// since the last pull (by listing etag). Unchanged manifests cost one
    /// shared list call, not a download each.
    pub async fn list_device_indexes(
        &self,
        folder_id: &str,
        exclude_device: &str,
    ) -> Result<Vec<(String, Manifest)>> {
        let prefix = self.join(&["devices"]);
        let suffix = format!("/{folder_id}.json");

        let mut paths: Vec<ObjPath> = Vec::new();
        let mut stream = self.store.list(Some(&prefix));
        while let Some(meta) = stream.next().await {
            let meta = meta.map_err(|e| map_err("list", e))?;
            let loc = meta.location.as_ref();
            if !loc.ends_with(&suffix) || loc.contains(&format!("/devices/{exclude_device}/")) {
                continue;
            }
            // Skip manifests whose content is unchanged since we last read
            // them (fall back to last_modified when the store has no etag).
            let stamp = meta
                .e_tag
                .clone()
                .unwrap_or_else(|| meta.last_modified.timestamp_millis().to_string());
            let mut etags = self.manifest_etags.lock().unwrap();
            if etags.get(loc) == Some(&stamp) {
                continue;
            }
            etags.insert(loc.to_string(), stamp);
            drop(etags);
            paths.push(meta.location);
        }

        let mut out = Vec::new();
        for path in paths {
            let device_id = device_id_from_index_path(path.as_ref()).unwrap_or_default();
            if device_id == exclude_device {
                continue;
            }
            let res = self.store.get(&path).await.map_err(|e| map_err("get", e))?;
            let bytes = res.bytes().await.map_err(|e| map_err("read", e))?;
            let manifest: Manifest = match serde_json::from_slice(&bytes) {
                Ok(m) => m,
                // Legacy (pre-v2) manifests were a bare array of files stored
                // alongside content-addressed blobs; treat as empty.
                Err(_) => continue,
            };
            out.push((device_id, manifest));
        }
        Ok(out)
    }

    /// List the files currently stored under a content root, keyed by their
    /// path relative to that root, with sizes.
    pub async fn list_root(&self, root: &str) -> Result<HashMap<String, u64>> {
        let prefix = self.join(&["folders", root]);
        let strip = format!("{}/", prefix.as_ref());
        let mut out = HashMap::new();
        let mut stream = self.store.list(Some(&prefix));
        while let Some(meta) = stream.next().await {
            let meta = meta.map_err(|e| map_err("list_root", e))?;
            let key = meta.location.as_ref();
            if let Some(rel) = key.strip_prefix(&strip) {
                out.insert(rel.to_string(), meta.size);
            }
        }
        Ok(out)
    }

    /// Whether the bucket already holds this exact content for the file.
    /// `remote_size` is the size reported by a prior list call, if the key
    /// exists there at all.
    pub async fn file_is_current(
        &self,
        root: &str,
        rel_path: &str,
        hash: &str,
        local_size: u64,
        remote_size: Option<u64>,
    ) -> bool {
        let key = self.file_path(root, rel_path);
        let key_str = key.as_ref().to_string();

        if self
            .uploaded
            .lock()
            .unwrap()
            .get(&key_str)
            .map(String::as_str)
            == Some(hash)
        {
            return true;
        }
        let Some(size) = remote_size else {
            return false; // not in the bucket at all
        };
        if !self.supports_metadata {
            // No metadata stamp available (WebDAV): trust a size match for
            // plain files; encrypted objects rely on the persistent cache.
            let current = !hash.starts_with("e2e:") && size == local_size;
            if current {
                self.uploaded
                    .lock()
                    .unwrap()
                    .insert(key_str, hash.to_string());
            }
            return current;
        }
        // Same key exists: confirm via the stored hash metadata.
        let opts = GetOptions {
            head: true,
            ..Default::default()
        };
        match self.store.get_opts(&key, opts).await {
            Ok(res) => {
                let stored = res
                    .attributes
                    .get(&Attribute::Metadata(HASH_META_KEY.into()))
                    .map(|v| v.as_ref().to_string());
                if stored.as_deref() == Some(hash) {
                    self.uploaded
                        .lock()
                        .unwrap()
                        .insert(key_str, hash.to_string());
                    true
                } else {
                    false
                }
            }
            Err(_) => false,
        }
    }

    /// Upload a file's contents to its readable path, stamping the BLAKE3
    /// hash as object metadata. Large files go up in multipart chunks so
    /// `on_bytes` can report live progress; small ones in a single put.
    pub async fn put_file(
        &self,
        root: &str,
        rel_path: &str,
        hash: &str,
        path: &FsPath,
        on_bytes: Option<ByteProgress>,
    ) -> Result<()> {
        let key = self.file_path(root, rel_path);
        let mut attributes = Attributes::new();
        attributes.insert(
            Attribute::Metadata(HASH_META_KEY.into()),
            hash.to_string().into(),
        );

        let size = tokio::fs::metadata(path).await?.len();
        // Providers without metadata (WebDAV) also lack multipart: single put.
        if size < MULTIPART_THRESHOLD || !self.supports_metadata {
            let data = tokio::fs::read(path).await?;
            let opts = PutOptions {
                attributes: if self.supports_metadata {
                    attributes
                } else {
                    Attributes::new()
                },
                ..Default::default()
            };
            self.store
                .put_opts(&key, PutPayload::from(data), opts)
                .await
                .map_err(|e| map_err("put_file", e))?;
            if let Some(cb) = &on_bytes {
                cb(size);
            }
        } else {
            self.put_file_multipart(&key, attributes, path, on_bytes)
                .await?;
        }

        self.uploaded
            .lock()
            .unwrap()
            .insert(key.as_ref().to_string(), hash.to_string());
        Ok(())
    }

    /// Chunked upload for large files, reporting progress per part.
    async fn put_file_multipart(
        &self,
        key: &ObjPath,
        attributes: Attributes,
        path: &FsPath,
        on_bytes: Option<ByteProgress>,
    ) -> Result<()> {
        use tokio::io::AsyncReadExt;

        let opts = object_store::PutMultipartOptions {
            attributes,
            ..Default::default()
        };
        let mut upload = self
            .store
            .put_multipart_opts(key, opts)
            .await
            .map_err(|e| map_err("multipart_init", e))?;

        let result: Result<()> = async {
            let mut file = tokio::fs::File::open(path).await?;
            let mut buf = vec![0u8; PART_SIZE];
            loop {
                // Fill a whole part (read() may return short counts).
                let mut filled = 0;
                while filled < PART_SIZE {
                    let n = file.read(&mut buf[filled..]).await?;
                    if n == 0 {
                        break;
                    }
                    filled += n;
                }
                if filled == 0 {
                    break;
                }
                upload
                    .put_part(PutPayload::from(buf[..filled].to_vec()))
                    .await
                    .map_err(|e| map_err("put_part", e))?;
                if let Some(cb) = &on_bytes {
                    cb(filled as u64);
                }
                if filled < PART_SIZE {
                    break;
                }
            }
            upload
                .complete()
                .await
                .map_err(|e| map_err("multipart_complete", e))?;
            Ok(())
        }
        .await;

        if result.is_err() {
            // Best effort: don't leave half-finished uploads accruing storage.
            let _ = upload.abort().await;
        }
        result
    }

    /// Remove a deleted file's object from the bucket (ignores absence).
    pub async fn delete_file(&self, root: &str, rel_path: &str) -> Result<()> {
        let key = self.file_path(root, rel_path);
        match self.store.delete(&key).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => {
                self.uploaded.lock().unwrap().remove(key.as_ref());
                Ok(())
            }
            Err(e) => Err(map_err("delete_file", e)),
        }
    }

    /// Stream an object's bytes to `sink` chunk by chunk (used by the
    /// files-on-demand hydration path, which writes into a placeholder).
    pub async fn stream_file(
        &self,
        root: &str,
        rel_path: &str,
        sink: &mut (dyn FnMut(&[u8]) -> Result<()> + Send),
    ) -> Result<()> {
        let key = self.file_path(root, rel_path);
        let res = self
            .store
            .get(&key)
            .await
            .map_err(|e| map_err("get_file", e))?;
        let mut stream = res.into_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| map_err("read_file", e))?;
            sink(&chunk)?;
        }
        Ok(())
    }

    /// Download a file into `dest` (atomically). Returns `false` if absent.
    pub async fn get_file_to(
        &self,
        root: &str,
        rel_path: &str,
        dest: &FsPath,
        on_bytes: Option<ByteProgress>,
    ) -> Result<bool> {
        self.fetch_key_to(&self.file_path(root, rel_path), dest, on_bytes)
            .await
    }

    // ---- Bucket browsing (the in-app S3 explorer) ---------------------------

    /// List one directory level under the content root. `path` is relative to
    /// `folders/` (empty string = top level, i.e. the synced folder names).
    pub async fn list_dir(&self, path: &str) -> Result<S3Listing> {
        let prefix = if path.trim_matches('/').is_empty() {
            self.join(&["folders"])
        } else {
            self.join(&["folders", path])
        };
        let result = self
            .store
            .list_with_delimiter(Some(&prefix))
            .await
            .map_err(|e| map_err("browse", e))?;

        let mut dirs: Vec<String> = result
            .common_prefixes
            .iter()
            .filter_map(|p| p.as_ref().rsplit('/').next().map(str::to_string))
            .collect();
        dirs.sort();

        let mut files: Vec<S3File> = result
            .objects
            .iter()
            .filter_map(|meta| {
                let key = meta.location.as_ref();
                let name = key.rsplit('/').next()?.to_string();
                Some(S3File {
                    name,
                    key: key.to_string(),
                    size: meta.size,
                    modified_ms: meta.last_modified.timestamp_millis(),
                })
            })
            .collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));

        Ok(S3Listing {
            path: path.trim_matches('/').to_string(),
            dirs,
            files,
        })
    }

    /// Download an arbitrary object (by full key, as returned in [`S3File`])
    /// into `dest`, e.g. from the in-app bucket explorer.
    pub async fn download_to(&self, key: &str, dest: &FsPath) -> Result<bool> {
        let path = ObjPath::parse(key).map_err(|e| map_err("key", e))?;
        self.fetch_key_to(&path, dest, None).await
    }

    /// Full object key for an explorer path (relative to `folders/`).
    pub fn explorer_key(&self, path: &str) -> String {
        self.join(&["folders", path]).as_ref().to_string()
    }

    /// Explorer path of a full object key, whether it points at a live
    /// object (`folders/<path>`) or a stored version
    /// (`versions/<path>/<ts>`, timestamp dropped). `None` for foreign keys.
    pub fn explorer_path_of_key(&self, key: &str) -> Option<String> {
        let live_base = format!("{}/", self.join(&["folders"]).as_ref());
        if let Some(p) = key.strip_prefix(&live_base) {
            return Some(p.to_string());
        }
        let version_base = format!("{}/", self.join(&["versions"]).as_ref());
        if let Some(p) = key.strip_prefix(&version_base) {
            return p.rsplit_once('/').map(|(path, _ts)| path.to_string());
        }
        None
    }

    /// Delete an arbitrary object by full key (explorer operations).
    pub async fn delete_key(&self, key: &str) -> Result<()> {
        let path = ObjPath::parse(key).map_err(|e| map_err("key", e))?;
        match self.store.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => {
                self.uploaded.lock().unwrap().remove(key);
                Ok(())
            }
            Err(e) => Err(map_err("delete", e)),
        }
    }

    /// Server-side copy by full keys (used for explorer renames).
    pub async fn copy_key(&self, from: &str, to: &str) -> Result<()> {
        let from = ObjPath::parse(from).map_err(|e| map_err("key", e))?;
        let to = ObjPath::parse(to).map_err(|e| map_err("key", e))?;
        self.store
            .copy(&from, &to)
            .await
            .map_err(|e| map_err("copy", e))
    }

    // ---- Version history / trash ---------------------------------------------
    //
    // Before a live object is overwritten or deleted, a copy is parked at
    // `<prefix>/versions/<explorer_path>/<timestamp_ms>`. This is app-level
    // versioning: it works on any S3-compatible provider and stays browsable.

    /// Snapshot the current live object (if any) into the versions area,
    /// pruning history beyond [`MAX_VERSIONS`]. A missing live object is fine
    /// (nothing to snapshot).
    pub async fn snapshot_version(&self, path: &str, ts_ms: i64) -> Result<()> {
        // Churn guard: at most one snapshot per file per cooldown window.
        {
            let mut last = self.last_snapshot.lock().unwrap();
            if let Some(prev) = last.get(path) {
                if ts_ms - prev < SNAPSHOT_COOLDOWN_MS {
                    return Ok(());
                }
            }
            last.insert(path.to_string(), ts_ms);
        }
        let live = self.join(&["folders", path]);
        let dest = self.join(&["versions", path, &ts_ms.to_string()]);
        match self.store.copy(&live, &dest).await {
            Ok(()) => {}
            Err(object_store::Error::NotFound { .. }) => return Ok(()),
            Err(e) => return Err(map_err("snapshot", e)),
        }
        let mut versions = self.list_versions(path).await?;
        // list_versions returns newest first; drop the tail.
        for stale in versions.split_off(MAX_VERSIONS.min(versions.len())) {
            let _ = self.delete_key(&stale.key).await;
        }
        Ok(())
    }

    /// All stored versions of a file, newest first. `name` holds the
    /// timestamp (ms) the snapshot was taken.
    pub async fn list_versions(&self, path: &str) -> Result<Vec<S3File>> {
        let prefix = self.join(&["versions", path]);
        let mut out: Vec<S3File> = Vec::new();
        let mut stream = self.store.list(Some(&prefix));
        while let Some(meta) = stream.next().await {
            let meta = meta.map_err(|e| map_err("list_versions", e))?;
            let key = meta.location.as_ref();
            let Some(ts_str) = key.rsplit('/').next() else {
                continue;
            };
            let Ok(ts) = ts_str.parse::<i64>() else {
                continue;
            };
            out.push(S3File {
                name: ts_str.to_string(),
                key: key.to_string(),
                size: meta.size,
                modified_ms: ts,
            });
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.modified_ms));
        Ok(out)
    }

    /// Copy a stored version back over the live object.
    pub async fn restore_version(&self, path: &str, version_key: &str) -> Result<()> {
        let from = ObjPath::parse(version_key).map_err(|e| map_err("key", e))?;
        let live = self.join(&["folders", path]);
        self.store
            .copy(&from, &live)
            .await
            .map_err(|e| map_err("restore", e))
    }

    /// Deleted files in an explorer directory: entries that still have
    /// version history but no live object. Returns each file's most recent
    /// version (its key is the version key to restore from).
    pub async fn list_deleted(&self, dir: &str) -> Result<Vec<S3File>> {
        let live = self.list_dir(dir).await?;
        let prefix = if dir.trim_matches('/').is_empty() {
            self.join(&["versions"])
        } else {
            self.join(&["versions", dir])
        };
        let result = self
            .store
            .list_with_delimiter(Some(&prefix))
            .await
            .map_err(|e| map_err("trash", e))?;

        let mut out = Vec::new();
        for p in &result.common_prefixes {
            let Some(name) = p.as_ref().rsplit('/').next().map(str::to_string) else {
                continue;
            };
            if live.files.iter().any(|f| f.name == name) || live.dirs.contains(&name) {
                continue;
            }
            let path = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            let versions = self.list_versions(&path).await?;
            if let Some(latest) = versions.into_iter().next() {
                out.push(S3File {
                    name,
                    key: latest.key,
                    size: latest.size,
                    modified_ms: latest.modified_ms,
                });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    /// Every object key under an explorer directory.
    pub async fn list_keys_under(&self, explorer_path: &str) -> Result<Vec<String>> {
        let prefix = self.join(&["folders", explorer_path]);
        let mut out = Vec::new();
        let mut stream = self.store.list(Some(&prefix));
        while let Some(meta) = stream.next().await {
            let meta = meta.map_err(|e| map_err("list", e))?;
            out.push(meta.location.as_ref().to_string());
        }
        Ok(out)
    }

    /// Stream an object to a local file, writing via a temp file + rename so
    /// a partial download never masquerades as the real thing.
    async fn fetch_key_to(
        &self,
        key: &ObjPath,
        dest: &FsPath,
        on_bytes: Option<ByteProgress>,
    ) -> Result<bool> {
        let res = match self.store.get(key).await {
            Ok(r) => r,
            Err(object_store::Error::NotFound { .. }) => return Ok(false),
            Err(e) => return Err(map_err("get_file", e)),
        };
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let tmp = dest.with_extension("charlytmp");
        {
            use tokio::io::AsyncWriteExt;
            let mut out = tokio::fs::File::create(&tmp).await?;
            let mut stream = res.into_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| map_err("read_file", e))?;
                out.write_all(&chunk).await?;
                if let Some(cb) = &on_bytes {
                    cb(chunk.len() as u64);
                }
            }
            out.flush().await?;
        }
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
    use crate::versioning::VersionVector;
    use object_store::memory::InMemory;

    fn mem_backend() -> (Arc<dyn ObjectStore>, S3Backend) {
        let store: Arc<dyn ObjectStore> = Arc::new(InMemory::new());
        let backend = S3Backend::with_store(store.clone(), "charlysync");
        (store, backend)
    }

    fn sample_file(rel: &str, hash: &str) -> IndexedFile {
        IndexedFile {
            rel_path: rel.to_string(),
            size: 5,
            mtime_ms: 1,
            hash: hash.to_string(),
            deleted: false,
            version: VersionVector::default(),
            updated_ms: 1,
        }
    }

    #[tokio::test]
    async fn files_round_trip_under_readable_paths() {
        let (store, backend) = mem_backend();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("hola.txt");
        std::fs::write(&src, b"hola!").unwrap();

        backend
            .put_file("Docs", "sub/hola.txt", "hash1", &src, None)
            .await
            .unwrap();

        // Stored at a readable key, not a hash.
        let listed = backend.list_root("Docs").await.unwrap();
        assert_eq!(listed.get("sub/hola.txt"), Some(&5));
        assert!(store
            .head(&ObjPath::from("charlysync/folders/Docs/sub/hola.txt"))
            .await
            .is_ok());

        // Unchanged content is detected as current (cache and, for a fresh
        // backend over the same store, via the blake3 metadata).
        assert!(
            backend
                .file_is_current("Docs", "sub/hola.txt", "hash1", 5, Some(5))
                .await
        );
        let fresh = S3Backend::with_store(store.clone(), "charlysync");
        assert!(
            fresh
                .file_is_current("Docs", "sub/hola.txt", "hash1", 5, Some(5))
                .await
        );
        assert!(
            !fresh
                .file_is_current("Docs", "sub/hola.txt", "other", 5, Some(5))
                .await
        );

        // Download round-trips the bytes.
        let dest = dir.path().join("out.txt");
        assert!(backend
            .get_file_to("Docs", "sub/hola.txt", &dest, None)
            .await
            .unwrap());
        assert_eq!(std::fs::read(&dest).unwrap(), b"hola!");

        // Delete removes the object; deleting again is not an error.
        backend.delete_file("Docs", "sub/hola.txt").await.unwrap();
        backend.delete_file("Docs", "sub/hola.txt").await.unwrap();
        assert!(backend.list_root("Docs").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn manifests_round_trip_between_devices() {
        let (_store, backend) = mem_backend();
        let files = vec![sample_file("a.txt", "h1"), sample_file("b/c.txt", "h2")];
        backend
            .put_index("dev-a", "folder1", "Docs", false, &files)
            .await
            .unwrap();

        // The uploading device is excluded from its own listing.
        assert!(backend
            .list_device_indexes("folder1", "dev-a")
            .await
            .unwrap()
            .is_empty());

        let seen = backend
            .list_device_indexes("folder1", "dev-b")
            .await
            .unwrap();
        assert_eq!(seen.len(), 1);
        let (device, manifest) = &seen[0];
        assert_eq!(device, "dev-a");
        assert_eq!(manifest.root, "Docs");
        assert_eq!(manifest.files.len(), 2);
    }

    #[tokio::test]
    async fn browse_lists_dirs_and_files_per_level() {
        let (_store, backend) = mem_backend();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("f.bin");
        std::fs::write(&src, b"data").unwrap();

        backend
            .put_file("Docs", "readme.md", "h1", &src, None)
            .await
            .unwrap();
        backend
            .put_file("Docs", "img/logo.png", "h2", &src, None)
            .await
            .unwrap();
        backend
            .put_file("Music", "song.mp3", "h3", &src, None)
            .await
            .unwrap();

        let top = backend.list_dir("").await.unwrap();
        assert_eq!(top.dirs, vec!["Docs".to_string(), "Music".to_string()]);
        assert!(top.files.is_empty());

        let docs = backend.list_dir("Docs").await.unwrap();
        assert_eq!(docs.dirs, vec!["img".to_string()]);
        assert_eq!(docs.files.len(), 1);
        assert_eq!(docs.files[0].name, "readme.md");
        assert_eq!(docs.files[0].size, 4);
        assert_eq!(docs.files[0].key, "charlysync/folders/Docs/readme.md");

        // Explorer download by full key.
        let dest = dir.path().join("dl.md");
        assert!(backend
            .download_to(&docs.files[0].key, &dest)
            .await
            .unwrap());
        assert_eq!(std::fs::read(&dest).unwrap(), b"data");
    }

    #[tokio::test]
    async fn versions_snapshot_restore_and_trash() {
        let (_store, backend) = mem_backend();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.txt");

        std::fs::write(&src, b"uno").unwrap();
        backend
            .put_file("Docs", "a.txt", "h1", &src, None)
            .await
            .unwrap();

        // Overwrite with a snapshot first (as the sync push does).
        backend.snapshot_version("Docs/a.txt", 1000).await.unwrap();
        std::fs::write(&src, b"dos").unwrap();
        backend
            .put_file("Docs", "a.txt", "h2", &src, None)
            .await
            .unwrap();

        let versions = backend.list_versions("Docs/a.txt").await.unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].modified_ms, 1000);

        // Restoring brings back the old content.
        backend
            .restore_version("Docs/a.txt", &versions[0].key)
            .await
            .unwrap();
        let dest = dir.path().join("restored.txt");
        assert!(backend
            .get_file_to("Docs", "a.txt", &dest, None)
            .await
            .unwrap());
        assert_eq!(std::fs::read(&dest).unwrap(), b"uno");

        // Deleting (with snapshot) lands the file in the trash listing.
        backend.snapshot_version("Docs/a.txt", 2000).await.unwrap();
        backend.delete_file("Docs", "a.txt").await.unwrap();
        let deleted = backend.list_deleted("Docs").await.unwrap();
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0].name, "a.txt");

        // Restoring from the trash brings it back to the live listing.
        backend
            .restore_version("Docs/a.txt", &deleted[0].key)
            .await
            .unwrap();
        assert!(backend.list_deleted("Docs").await.unwrap().is_empty());
        assert_eq!(backend.list_root("Docs").await.unwrap().len(), 1);
    }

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
