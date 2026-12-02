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

/// Application-layer protocol identifier negotiated on every connection.
pub const ALPN: &[u8] = b"charlysync/sync/1";

/// Maximum size of a single JSON control frame (64 MiB) to bound allocations.
const MAX_FRAME: u32 = 64 * 1024 * 1024;

/// Copy buffer size for file streaming.
const IO_BUF: usize = 64 * 1024;

/// A request sent by the puller over a fresh bidirectional stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Request {
    /// Ask for the full index (including tombstones) of a folder.
    Index { folder: String },
    /// Ask for the content of a single file.
    File { folder: String, path: String },
    /// Ask which folders the peer publishes, so a device can adopt them
    /// without being told their ids by hand.
    Workspace,
}

/// Server-side hook the transport calls to answer peer requests. Implemented by
/// the engine.
pub trait P2pHandler: Send + Sync + 'static {
    /// Full index (including tombstones) for a folder this device hosts.
    fn local_index(&self, folder: &str) -> Vec<IndexedFile>;
    /// Resolve a folder-relative path to an absolute on-disk path, if the
    /// folder is configured here.
    fn resolve_file(&self, folder: &str, rel_path: &str) -> Option<PathBuf>;
    /// This device's workspace manifest, JSON-encoded. Kept opaque so the
    /// transport stays independent of the engine's manifest type.
    fn workspace_manifest_json(&self) -> Vec<u8>;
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
    pub async fn connect(&self, node_id: &str) -> Result<PeerConnection> {
        connect_via(&self.endpoint, node_id).await
    }

    /// Gracefully shut the node down.
    pub async fn shutdown(self) {
        self.accept_task.abort();
        self.endpoint.close().await;
    }
}

/// Connect to a peer by `EndpointId` string using the given endpoint.
pub async fn connect_via(endpoint: &Endpoint, node_id: &str) -> Result<PeerConnection> {
    let endpoint_id = EndpointId::from_str(node_id)
        .map_err(|e| CoreError::Other(anyhow::anyhow!("invalid endpoint id: {e}")))?;
    let conn = endpoint
        .connect(endpoint_id, ALPN)
        .await
        .map_err(|e| CoreError::Other(anyhow::anyhow!("connect failed: {e}")))?;
    Ok(PeerConnection { conn })
}

/// An open connection to a single peer. Each request runs on its own stream.
pub struct PeerConnection {
    conn: Connection,
}

impl PeerConnection {
    /// Fetch a peer's full folder index.
    pub async fn fetch_index(&self, folder: &str) -> Result<Vec<IndexedFile>> {
        let (mut send, mut recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("open_bi failed: {e}")))?;

        let req = serde_json::to_vec(&Request::Index {
            folder: folder.to_string(),
        })?;
        write_frame(&mut send, &req).await?;
        send.finish()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("finish failed: {e}")))?;

        let payload = read_frame(&mut recv).await?;
        let files: Vec<IndexedFile> = serde_json::from_slice(&payload)?;
        Ok(files)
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

        let req = serde_json::to_vec(&Request::Workspace)?;
        write_frame(&mut send, &req).await?;
        send.finish()
            .map_err(|e| CoreError::Other(anyhow::anyhow!("finish failed: {e}")))?;

        read_frame(&mut recv).await
    }

    /// Download a single file from the peer into `dest`. Returns `false` if the
    /// peer did not have the file. Writes to a temporary file first, then
    /// atomically renames into place.
    pub async fn fetch_file(&self, folder: &str, rel_path: &str, dest: &Path) -> Result<bool> {
        let (mut send, mut recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Other(anyhow::anyhow!("open_bi failed: {e}")))?;

        let req = serde_json::to_vec(&Request::File {
            folder: folder.to_string(),
            path: rel_path.to_string(),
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

        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let tmp = dest.with_extension("charlytmp");
        {
            let mut file = tokio::fs::File::create(&tmp).await?;
            let mut remaining = size;
            let mut buf = vec![0u8; IO_BUF];
            while remaining > 0 {
                let want = remaining.min(buf.len() as u64) as usize;
                recv.read_exact(&mut buf[..want])
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("read body: {e}")))?;
                file.write_all(&buf[..want]).await?;
                remaining -= want as u64;
            }
            file.flush().await?;
        }
        tokio::fs::rename(&tmp, dest).await?;
        Ok(true)
    }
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
    loop {
        match conn.accept_bi().await {
            Ok((send, recv)) => {
                let handler = handler.clone();
                tokio::spawn(async move {
                    if let Err(e) = serve_request(send, recv, handler).await {
                        tracing::debug!("request handling ended: {e}");
                    }
                });
            }
            Err(_) => break, // connection closed
        }
    }
}

/// Handle a single request stream. Generic over the stream types (which iroh
/// does not expose by a public name) via the tokio async IO traits that the
/// underlying QUIC streams implement.
async fn serve_request<S, R>(mut send: S, mut recv: R, handler: Arc<dyn P2pHandler>) -> Result<()>
where
    S: AsyncWriteExt + Unpin,
    R: AsyncReadExt + Unpin,
{
    let payload = read_frame(&mut recv).await?;
    let req: Request = serde_json::from_slice(&payload)?;

    match req {
        Request::Index { folder } => {
            let files = handler.local_index(&folder);
            let body = serde_json::to_vec(&files)?;
            write_frame(&mut send, &body).await?;
        }
        Request::Workspace => {
            let body = handler.workspace_manifest_json();
            write_frame(&mut send, &body).await?;
        }
        Request::File { folder, path } => match handler.resolve_file(&folder, &path) {
            Some(abs) if abs.is_file() => {
                let mut file = tokio::fs::File::open(&abs).await?;
                let size = file.metadata().await?.len();
                send.write_u8(1)
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("write found: {e}")))?;
                send.write_u64(size)
                    .await
                    .map_err(|e| CoreError::Other(anyhow::anyhow!("write size: {e}")))?;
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
    }

    impl P2pHandler for MockHandler {
        fn local_index(&self, _folder: &str) -> Vec<IndexedFile> {
            self.files.clone()
        }
        fn resolve_file(&self, _folder: &str, rel_path: &str) -> Option<PathBuf> {
            (rel_path == "a.txt").then(|| self.file_path.clone())
        }
        fn workspace_manifest_json(&self) -> Vec<u8> {
            br#"{"version":1,"folders":[{"id":"abc","label":"Docs"}],"apps":[]}"#.to_vec()
        }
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

        let handler = Arc::new(MockHandler {
            files: sample_index(),
            file_path: PathBuf::new(),
        });
        let server = tokio::spawn(serve_request(server_send, server_recv, handler));

        let req = serde_json::to_vec(&Request::Index {
            folder: "f".into(),
        })
        .unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let payload = read_frame(&mut client_recv).await.unwrap();
        let files: Vec<IndexedFile> = serde_json::from_slice(&payload).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].rel_path, "a.txt");

        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn workspace_request_returns_manifest() {
        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler {
            files: sample_index(),
            file_path: PathBuf::new(),
        });
        let server = tokio::spawn(serve_request(server_send, server_recv, handler));

        let req = serde_json::to_vec(&Request::Workspace).unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let payload = read_frame(&mut client_recv).await.unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(manifest["folders"][0]["id"], "abc");

        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn file_request_streams_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"hello").unwrap();

        let (mut client_send, server_recv) = tokio::io::duplex(64 * 1024);
        let (server_send, mut client_recv) = tokio::io::duplex(64 * 1024);

        let handler = Arc::new(MockHandler {
            files: sample_index(),
            file_path: path,
        });
        let server = tokio::spawn(serve_request(server_send, server_recv, handler));

        let req = serde_json::to_vec(&Request::File {
            folder: "f".into(),
            path: "a.txt".into(),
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

        let handler = Arc::new(MockHandler {
            files: sample_index(),
            file_path: PathBuf::new(),
        });
        let server = tokio::spawn(serve_request(server_send, server_recv, handler));

        let req = serde_json::to_vec(&Request::File {
            folder: "f".into(),
            path: "missing.txt".into(),
        })
        .unwrap();
        write_frame(&mut client_send, &req).await.unwrap();
        client_send.shutdown().await.unwrap();

        let found = client_recv.read_u8().await.unwrap();
        assert_eq!(found, 0);

        server.await.unwrap().unwrap();
    }
}
