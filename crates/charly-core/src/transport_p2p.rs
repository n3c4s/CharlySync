//! Peer-to-peer transport built directly on iroh.
//!
//! Rather than depending on the fast-moving `iroh-blobs`/`iroh-gossip` crates,
//! CharlySync speaks a tiny request/response protocol over iroh's
//! mutually-authenticated QUIC streams. The `presets::N0` configuration gives
//! us NAT traversal, public relays, and `EndpointId`-based discovery out of the
//! box, so devices find each other by id alone with zero self-hosted
//! infrastructure.
//!
//! The protocol is intentionally pull-based: each device periodically connects
//! to its known peers and pulls the index and any newer file content it needs.
//! Two devices that both pull from each other converge without a separate push
//! path.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use iroh::endpoint::{presets, Connection};
use iroh::{Endpoint, EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::{CoreError, Result};
use crate::index::IndexedFile;
use crate::transport_s3::ByteProgress;

/// Application-layer protocol identifier negotiated on every connection.
pub const ALPN: &[u8] = b"charlysync/sync/1";

/// Maximum size of a single JSON control frame (64 MiB) to bound allocations.
const MAX_FRAME: u32 = 64 * 1024 * 1024;

/// Copy buffer size for file streaming. Large enough that a multi-gigabyte
/// transfer is not dominated by per-chunk syscalls and tokio blocking hops.
const IO_BUF: usize = 512 * 1024;

/// How many files to pull from one peer at a time. QUIC multiplexes streams
/// over the single connection, so overlapping requests hides the per-file
/// round trip that otherwise dominates folders full of small files.
pub const MAX_CONCURRENT_FILES: usize = 8;

/// What the puller sends on every stream: the request plus proof that it
/// belongs in this cluster.
///
/// QUIC already tells the server *which* device is calling, but not whether
/// that device is allowed to read these folders. Without the proof, anyone who
/// learned a node id could pull its contents.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Envelope {
    /// Cluster proof bound to (caller, callee); absent on devices that have
    /// not joined a cluster yet.
    #[serde(default)]
    auth: Option<String>,
    /// The caller's display name, so a device it auto-pairs with can label it.
    #[serde(default)]
    device_name: String,
    request: Request,
}

/// A request sent by the puller over a fresh bidirectional stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Request {
    /// Ask for the full index (including tombstones) of a folder.
    Index { folder: String },
    /// Ask only for a fingerprint of that index, so an unchanged folder costs
    /// one small round trip instead of the whole index.
    IndexDigest { folder: String },
    /// Ask for the content of a single file, starting at `offset` so an
    /// interrupted transfer can pick up where it stopped.
    File {
        folder: String,
        path: String,
        #[serde(default)]
        offset: u64,
    },
    /// Ask which folders the peer publishes, so a device can adopt them
    /// without being told their ids by hand.
    Workspace,
}

/// Server-side hook the transport calls to answer peer requests. Implemented by
/// the engine.
pub trait P2pHandler: Send + Sync + 'static {
    /// Decide whether `peer` may talk to this device at all, given the proof
    /// it presented. Implementations may also use this to auto-pair a device
    /// that proved it shares the cluster secret.
    ///
    /// Answering `true` is not blanket access: every method below is still
    /// asked about the specific `peer`, because a guest is admitted for only
    /// a named subset of folders.
    fn authorize(&self, peer: &str, auth: Option<&str>, device_name: &str) -> bool;
    /// Credentials to attach to outgoing requests to `peer`: a proof of
    /// membership and this device's display name.
    fn credentials_for(&self, peer: &str) -> (Option<String>, String);
    /// Full index (including tombstones) for a folder, or empty when `peer`
    /// has not been granted that folder.
    fn local_index(&self, peer: &str, folder: &str) -> Vec<IndexedFile>;
    /// Resolve a folder-relative path to an absolute on-disk path, if the
    /// folder is configured here and `peer` is allowed to read it.
    fn resolve_file(&self, peer: &str, folder: &str, rel_path: &str) -> Option<PathBuf>;
    /// This device's workspace manifest as `peer` is allowed to see it,
    /// JSON-encoded. Kept opaque so the transport stays independent of the
    /// engine's manifest type.
    fn workspace_manifest_json(&self, peer: &str) -> Vec<u8>;
}

/// A running P2P node: an iroh endpoint plus a background accept loop.
pub struct P2pNode {
    endpoint: Endpoint,
    accept_task: tokio::task::JoinHandle<()>,
}

impl P2pNode {
    /// Bind an endpoint using the device's ed25519 secret key and start serving
    /// requests via `handler`. Discovery and public relays are enabled (via the
    /// n0 preset) so the node is reachable by `EndpointId` across the internet.
    pub async fn spawn(secret_bytes: [u8; 32], handler: Arc<dyn P2pHandler>) -> Result<Self> {
        let secret_key = SecretKey::from_bytes(&secret_bytes);
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(secret_key)
            .alpns(vec![ALPN.to_vec()])
            // The n0 preset only resolves peers through DNS and public relays.
            // mDNS lets two machines on the same LAN find each other's local
            // address immediately and transfer directly instead of being
            // relayed across the internet.
            .address_lookup(iroh_mdns_address_lookup::MdnsAddressLookup::builder())
            .bind()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("iroh bind failed: {e}")))?;

        let accept_endpoint = endpoint.clone();
        let accept_task = tokio::spawn(async move {
            accept_loop(accept_endpoint, handler).await;
        });

        Ok(Self {
            endpoint,
            accept_task,
        })
    }

    /// This node's `EndpointId` as a shareable string.
    pub fn node_id(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// A clone of the underlying endpoint handle (cheap; `Endpoint` is `Clone`).
    /// Lets callers connect without holding a lock on the node across `.await`.
    pub fn endpoint(&self) -> Endpoint {
        self.endpoint.clone()
    }

    /// Open an authenticated connection to a peer identified by its
    /// `EndpointId` string.
    pub async fn connect(
        &self,
        node_id: &str,
        auth: Option<String>,
        device_name: String,
    ) -> Result<PeerConnection> {
        connect_via(&self.endpoint, node_id, auth, device_name).await
    }

    /// Gracefully shut the node down.
    pub async fn shutdown(self) {
        self.accept_task.abort();
        self.endpoint.close().await;
    }
}

/// Connect to a peer by `EndpointId` string using the given endpoint.
pub async fn connect_via(
    endpoint: &Endpoint,
    node_id: &str,
    auth: Option<String>,
    device_name: String,
) -> Result<PeerConnection> {
    let endpoint_id = EndpointId::from_str(node_id)
        .map_err(|e| CoreError::Other(anyhow::anyhow!("invalid endpoint id: {e}")))?;
    let conn = endpoint
        .connect(endpoint_id, ALPN)
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("connect failed: {e}")))?;
    Ok(PeerConnection {
        conn,
        auth,
        device_name,
    })
}

/// An open connection to a single peer. Each request runs on its own stream.
pub struct PeerConnection {
    conn: Connection,
    auth: Option<String>,
    device_name: String,
}

impl PeerConnection {
    /// Wrap a request with this connection's credentials.
    fn envelope(&self, request: Request) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&Envelope {
            auth: self.auth.clone(),
            device_name: self.device_name.clone(),
            request,
        })?)
    }

    /// Fetch a peer's full folder index.
    pub async fn fetch_index(&self, folder: &str) -> Result<Vec<IndexedFile>> {
        let (mut send, mut recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("open_bi failed: {e}")))?;

        let req = self.envelope(Request::Index {
            folder: folder.to_string(),
        })?;
        write_frame(&mut send, &req).await?;
        send.finish()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("finish failed: {e}")))?;

        let payload = read_frame(&mut recv).await?;
        let files: Vec<IndexedFile> = serde_json::from_slice(&payload)?;
        Ok(files)
    }

    /// Fetch the fingerprint of a peer's folder index.
    pub async fn fetch_index_digest(&self, folder: &str) -> Result<String> {
        let (mut send, mut recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("open_bi failed: {e}")))?;

        let req = self.envelope(Request::IndexDigest {
            folder: folder.to_string(),
        })?;
        write_frame(&mut send, &req).await?;
        send.finish()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("finish failed: {e}")))?;

        let payload = read_frame(&mut recv).await?;
        String::from_utf8(payload).map_err(|e| CoreError::Other(anyhow::anyhow!("bad digest: {e}")))
    }

    /// Fetch a peer's workspace manifest as raw JSON. Peers running a protocol
    /// version that predates this request simply fail the stream, which the
    /// caller treats as "offers nothing".
    pub async fn fetch_workspace(&self) -> Result<Vec<u8>> {
        let (mut send, mut recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("open_bi failed: {e}")))?;

        let req = self.envelope(Request::Workspace)?;
        write_frame(&mut send, &req).await?;
        send.finish()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("finish failed: {e}")))?;

        read_frame(&mut recv).await
    }

    /// Download a single file from the peer into `dest`. Returns `false` if the
    /// peer did not have the file. Writes to a temporary file first, then
    /// atomically renames into place.
    pub async fn fetch_file(
        &self,
        folder: &str,
        rel_path: &str,
        dest: &Path,
        expected_hash: &str,
        on_bytes: Option<ByteProgress>,
    ) -> Result<bool> {
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        // Staged under a name derived from the content hash, so a transfer cut
        // short by a reboot or a dropped link resumes instead of restarting,
        // while a file whose content changed meanwhile gets a fresh staging
        // file rather than being appended to.
        let tmp = temp_path_for(dest, expected_hash);
        let offset = tokio::fs::metadata(&tmp)
            .await
            .map(|m| m.len())
            .unwrap_or(0);

        let (mut send, mut recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("open_bi failed: {e}")))?;

        let req = self.envelope(Request::File {
            folder: folder.to_string(),
            path: rel_path.to_string(),
            offset,
        })?;
        write_frame(&mut send, &req).await?;
        send.finish()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("finish failed: {e}")))?;

        let found = recv
            .read_u8()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("read found flag: {e}")))?;
        if found == 0 {
            return Ok(false);
        }
        let size = recv
            .read_u64()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("read size: {e}")))?;

        // A peer whose copy shrank below our staged bytes invalidates the
        // resume point; start the file over.
        let offset = if offset > size { 0 } else { offset };
        {
            let mut file = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(offset == 0)
                .append(offset > 0)
                .open(&tmp)
                .await?;
            let mut remaining = size - offset;
            let mut buf = vec![0u8; IO_BUF];
            while remaining > 0 {
                let want = remaining.min(buf.len() as u64) as usize;
                recv.read_exact(&mut buf[..want])
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("read body: {e}")))?;
                file.write_all(&buf[..want]).await?;
                remaining -= want as u64;
                if let Some(cb) = &on_bytes {
                    cb(want as u64);
                }
            }
            file.flush().await?;
        }

        // Resuming assumes the staged bytes still belong to the file we are
        // being sent. Hashing before publishing turns a wrong assumption into
        // a retry on the next pass instead of a silently corrupted file.
        if !expected_hash.is_empty() {
            let staged = tmp.clone();
            let actual = tokio::task::spawn_blocking(move || crate::index::hash_file(&staged))
                .await
                .map_err(|e| CoreError::Other(anyhow::anyhow!("hash task failed: {e}")))??;
            if actual != expected_hash {
                let _ = tokio::fs::remove_file(&tmp).await;
                tracing::warn!(%rel_path, "discarded a download whose content did not match");
                return Ok(false);
            }
        }

        tokio::fs::rename(&tmp, dest).await?;
        Ok(true)
    }
}

/// Staging path for an incoming file.
///
/// Keyed on the file name plus the expected content hash: that keeps
/// concurrent downloads in one directory apart (`with_extension` alone would
/// map `a.txt` and `a.md` onto the same file) while staying stable across
/// attempts, which is what makes resuming possible. The `.charlytmp` suffix is
/// what the scanner looks for to ignore partial downloads.
fn temp_path_for(dest: &Path, expected_hash: &str) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let tag = if expected_hash.is_empty() {
        "nohash"
    } else {
        &expected_hash[..expected_hash.len().min(16)]
    };
    dest.with_file_name(format!("{name}.{tag}.charlytmp"))
}

/// Accept inbound connections and dispatch each to its own task.
async fn accept_loop(endpoint: Endpoint, handler: Arc<dyn P2pHandler>) {
    while let Some(incoming) = endpoint.accept().await {
        let handler = handler.clone();
        tokio::spawn(async move {
            match incoming.await {
                Ok(conn) => handle_conn(conn, handler).await,
                Err(e) => tracing::warn!("inbound connection failed: {e}"),
            }
        });
    }
}

/// Serve all request streams on a single peer connection until it closes.
async fn handle_conn(conn: Connection, handler: Arc<dyn P2pHandler>) {
    let peer = conn.remote_id().to_string();
    tracing::debug!(%peer, "peer connected");
    // Ends when accept_bi fails, which is how a closed connection reports.
    while let Ok((send, recv)) = conn.accept_bi().await {
        let handler = handler.clone();
        let peer = peer.clone();
        tokio::spawn(async move {
            if let Err(e) = serve_request(send, recv, handler, &peer).await {
                tracing::debug!("request handling ended: {e}");
            }
        });
    }
}

/// Handle a single request stream. Generic over the stream types (which iroh
/// does not expose by a public name) via the tokio async IO traits that the
/// underlying QUIC streams implement.
async fn serve_request<S, R>(
    mut send: S,
    mut recv: R,
    handler: Arc<dyn P2pHandler>,
    peer: &str,
) -> Result<()>
where
    S: AsyncWriteExt + Unpin,
    R: AsyncReadExt + Unpin,
{
    let payload = read_frame(&mut recv).await?;
    let envelope: Envelope = serde_json::from_slice(&payload)?;

    if !handler.authorize(peer, envelope.auth.as_deref(), &envelope.device_name) {
        tracing::warn!(%peer, "rejected an unauthorized request");
        return Err(CoreError::Other(anyhow::anyhow!(
            "peer {peer} is not authorized"
        )));
    }

    match envelope.request {
        Request::Index { folder } => {
            let files = handler.local_index(peer, &folder);
            let body = serde_json::to_vec(&files)?;
            write_frame(&mut send, &body).await?;
        }
        Request::IndexDigest { folder } => {
            let digest = crate::index::index_digest(&handler.local_index(peer, &folder));
            write_frame(&mut send, digest.as_bytes()).await?;
        }
        Request::Workspace => {
            let body = handler.workspace_manifest_json(peer);
            write_frame(&mut send, &body).await?;
        }
        Request::File {
            folder,
            path,
            offset,
        } => match handler.resolve_file(peer, &folder, &path) {
            Some(abs) if abs.is_file() => {
                let mut file = tokio::fs::File::open(&abs).await?;
                let size = file.metadata().await?.len();
                send.write_u8(1)
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("write found: {e}")))?;
                send.write_u64(size)
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("write size: {e}")))?;
                if offset > 0 && offset < size {
                    use tokio::io::AsyncSeekExt;
                    file.seek(std::io::SeekFrom::Start(offset)).await?;
                }
                let mut buf = vec![0u8; IO_BUF];
                loop {
                    let n = file.read(&mut buf).await?;
                    if n == 0 {
                        break;
                    }
                    send.write_all(&buf[..n])
                        .await
                        .map_err(|e| CoreError::Other(anyhow::anyhow!("write body: {e}")))?;
                }
            }
            _ => {
                send.write_u8(0)
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("write not-found: {e}")))?;
            }
        },
    }

    // Close the send side so the puller sees a clean end of response.
    send.shutdown()
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("shutdown failed: {e}")))?;
    Ok(())
}

/// Derive the `EndpointId` string for a device from its raw ed25519 secret key.
pub fn node_id_from_secret(secret_bytes: &[u8; 32]) -> String {
    SecretKey::from_bytes(secret_bytes).public().to_string()
}

async fn write_frame<W: AsyncWriteExt + Unpin>(w: &mut W, bytes: &[u8]) -> Result<()> {
    let len = bytes.len() as u32;
    w.write_u32(len)
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("write len: {e}")))?;
    w.write_all(bytes)
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("write frame: {e}")))?;
    Ok(())
}

async fn read_frame<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<Vec<u8>> {
    let len = r
        .read_u32()
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("read len: {e}")))?;
    if len > MAX_FRAME {
        return Err(CoreError::Other(anyhow::anyhow!(
            "frame too large: {len} bytes"
        )));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("read frame: {e}")))?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::versioning::VersionVector;

    struct MockHandler {
        files: Vec<IndexedFile>,
        file_path: PathBuf,
        /// Folder the caller is allowed to read. `None` means everything,
        /// standing in for one of the user's own machines.
        allowed_folder: Option<String>,
    }

    impl MockHandler {
        fn new(files: Vec<IndexedFile>, file_path: PathBuf) -> Self {
            Self {
                files,
                file_path,
                allowed_folder: None,
            }
        }

        fn may_read(&self, folder: &str) -> bool {
            self.allowed_folder.as_deref().is_none_or(|a| a == folder)
        }
    }

    impl P2pHandler for MockHandler {
        fn authorize(&self, _peer: &str, auth: Option<&str>, _name: &str) -> bool {
            auth == Some("good-proof")
        }
        fn credentials_for(&self, _peer: &str) -> (Option<String>, String) {
            (Some("good-proof".into()), "mock".into())
        }
        fn local_index(&self, _peer: &str, folder: &str) -> Vec<IndexedFile> {
            if !self.may_read(folder) {
                return Vec::new();
            }
            self.files.clone()
        }
        fn resolve_file(&self, _peer: &str, folder: &str, rel_path: &str) -> Option<PathBuf> {
            (self.may_read(folder) && rel_path == "a.txt").then(|| self.file_path.clone())
        }
        fn workspace_manifest_json(&self, _peer: &str) -> Vec<u8> {
            br#"{"version":1,"folders":[{"id":"abc","label":"Docs"}],"apps":[]}"#.to_vec()
        }
    }

    /// A request carrying the proof `MockHandler` accepts.
    fn test_envelope(request: Request) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(&Envelope {
            auth: Some("good-proof".into()),
            device_name: "tester".into(),
            request,
        })
    }

    fn sample_index() -> Vec<IndexedFile> {
        vec![IndexedFile {
            rel_path: "a.txt".into(),
            size: 5,
            mtime_ms: 1,
            hash: "deadbeef".into(),
            deleted: false,
            version: VersionVector::new(),
            updated_ms: 1,
        }]
    }

    #[tokio::test]
    async fn index_request_roundtrips_over_duplex() {
        // Two duplex channels emulate one bidirectional QUIC stream.
        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler::new(sample_index(), PathBuf::new()));
        let server =
            tokio::spawn(
                async move { serve_request(server_send, server_recv, handler, "peer").await },
            );

        let req = test_envelope(Request::Index { folder: "f".into() }).unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let payload = read_frame(&mut client_recv).await.unwrap();
        let files: Vec<IndexedFile> = serde_json::from_slice(&payload).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].rel_path, "a.txt");

        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn request_without_cluster_proof_is_refused() {
        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler::new(sample_index(), PathBuf::new()));
        let server = tokio::spawn(async move {
            serve_request(server_send, server_recv, handler, "stranger").await
        });

        let req = serde_json::to_vec(&Envelope {
            auth: None,
            device_name: "stranger".into(),
            request: Request::Index { folder: "f".into() },
        })
        .unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        assert!(server.await.unwrap().is_err());
        assert!(read_frame(&mut client_recv).await.is_err());
    }

    #[tokio::test]
    async fn workspace_request_returns_manifest() {
        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler::new(sample_index(), PathBuf::new()));
        let server =
            tokio::spawn(
                async move { serve_request(server_send, server_recv, handler, "peer").await },
            );

        let req = test_envelope(Request::Workspace).unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let payload = read_frame(&mut client_recv).await.unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(manifest["folders"][0]["id"], "abc");

        server.await.unwrap().unwrap();
    }

    /// Being let in is not the same as being let in everywhere: a guest asking
    /// for a folder outside their grant gets an empty index and no file, even
    /// though their proof is valid.
    #[tokio::test]
    async fn guest_cannot_read_a_folder_outside_its_grant() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"hello").unwrap();

        for (request, expect_empty_index) in [
            (
                Request::Index {
                    folder: "private".into(),
                },
                true,
            ),
            (
                Request::File {
                    folder: "private".into(),
                    path: "a.txt".into(),
                    offset: 0,
                },
                false,
            ),
        ] {
            let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
            let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

            let mut handler = MockHandler::new(sample_index(), path.clone());
            handler.allowed_folder = Some("shared".into());
            let handler = Arc::new(handler);
            let server = tokio::spawn(async move {
                serve_request(server_send, server_recv, handler, "guest").await
            });

            let req = test_envelope(request).unwrap();
            write_frame(&mut client_send, &req).await.unwrap();
            client_send.shutdown().await.unwrap();

            if expect_empty_index {
                let payload = read_frame(&mut client_recv).await.unwrap();
                let files: Vec<IndexedFile> = serde_json::from_slice(&payload).unwrap();
                assert!(files.is_empty(), "guest saw a folder it was not granted");
            } else {
                // 0 is the "no such file" flag the client turns into Ok(false).
                assert_eq!(client_recv.read_u8().await.unwrap(), 0);
            }
            server.await.unwrap().unwrap();
        }
    }

    /// The same guest reading what it *was* granted still works.
    #[tokio::test]
    async fn guest_can_read_the_folder_it_was_granted() {
        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let mut handler = MockHandler::new(sample_index(), PathBuf::new());
        handler.allowed_folder = Some("shared".into());
        let handler = Arc::new(handler);
        let server =
            tokio::spawn(
                async move { serve_request(server_send, server_recv, handler, "guest").await },
            );

        let req = test_envelope(Request::Index {
            folder: "shared".into(),
        })
        .unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let payload = read_frame(&mut client_recv).await.unwrap();
        let files: Vec<IndexedFile> = serde_json::from_slice(&payload).unwrap();
        assert_eq!(files.len(), 1);

        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn file_request_streams_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"hello").unwrap();

        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler::new(sample_index(), path));
        let server =
            tokio::spawn(
                async move { serve_request(server_send, server_recv, handler, "peer").await },
            );

        let req = test_envelope(Request::File {
            folder: "f".into(),
            path: "a.txt".into(),
            offset: 0,
        })
        .unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let found = client_recv.read_u8().await.unwrap();
        assert_eq!(found, 1);
        let size = client_recv.read_u64().await.unwrap();
        assert_eq!(size, 5);
        let mut buf = vec![0u8; size as usize];
        client_recv.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"hello");

        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn missing_file_returns_not_found() {
        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler::new(sample_index(), PathBuf::new()));
        let server =
            tokio::spawn(
                async move { serve_request(server_send, server_recv, handler, "peer").await },
            );

        let req = test_envelope(Request::File {
            folder: "f".into(),
            path: "missing.txt".into(),
            offset: 0,
        })
        .unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let found = client_recv.read_u8().await.unwrap();
        assert_eq!(found, 0);

        server.await.unwrap().unwrap();
    }
}
