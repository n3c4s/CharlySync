//! Device identity and cluster membership.
//!
//! Every CharlySync device owns a long-lived ed25519 keypair. The public key
//! doubles as the device's `NodeId` on the iroh network, so the same key that
//! authenticates the device also addresses it for P2P connections.
//!
//! A *cluster* is the set of devices that belong to the same user. Because all
//! machines share a single owner, trust is modelled with a single shared secret
//! (the "cluster code") rather than per-pair authorization. Devices that hold
//! the same cluster secret consider each other trusted and will sync.

use std::path::Path;

use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Lowercase, no-padding base32 keeps node ids and cluster codes easy to read,
/// type, and share across devices.
fn encoder() -> data_encoding::Encoding {
    let mut spec = data_encoding::Specification::new();
    spec.symbols.push_str("abcdefghijklmnopqrstuvwxyz234567");
    spec.encoding().expect("valid base32 spec")
}

/// The persisted, on-disk representation of a device's identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredIdentity {
    /// Human-friendly device name (e.g. "PC-Casa", "Laptop-Viajes").
    name: String,
    /// 32-byte ed25519 secret key, hex-encoded.
    secret_key_hex: String,
    /// Shared cluster secret, hex-encoded. Absent until the device joins or
    /// creates a cluster.
    cluster_secret_hex: Option<String>,
}

/// A device's runtime identity.
#[derive(Clone)]
pub struct DeviceIdentity {
    name: String,
    signing_key: SigningKey,
    cluster: Option<ClusterSecret>,
}

impl std::fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceIdentity")
            .field("name", &self.name)
            .field("node_id", &self.node_id())
            .field("has_cluster", &self.cluster.is_some())
            .finish()
    }
}

impl DeviceIdentity {
    /// Generate a brand-new identity with a random keypair.
    pub fn generate(name: impl Into<String>) -> Self {
        let signing_key = SigningKey::generate(&mut OsRng);
        Self {
            name: name.into(),
            signing_key,
            cluster: None,
        }
    }

    /// The device's display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Update the device's display name.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    /// Raw 32-byte ed25519 secret key. Used to construct the iroh secret key
    /// in the P2P transport without leaking iroh types into the core API.
    pub fn secret_key_bytes(&self) -> [u8; 32] {
        self.signing_key.to_bytes()
    }

    /// Raw 32-byte ed25519 public key (the `NodeId`).
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.signing_key.verifying_key().to_bytes()
    }

    /// The device's `EndpointId` as a shareable string, formatted identically
    /// to iroh so it can be pasted directly when pairing devices.
    pub fn node_id(&self) -> String {
        iroh::PublicKey::from_bytes(&self.public_key_bytes())
            .map(|pk| pk.to_string())
            .unwrap_or_default()
    }

    /// The cluster this device belongs to, if any.
    pub fn cluster(&self) -> Option<&ClusterSecret> {
        self.cluster.as_ref()
    }

    /// Create a new cluster, generating a fresh shared secret, and join it.
    /// Returns the cluster code to share with the user's other devices.
    pub fn create_cluster(&mut self) -> String {
        let secret = ClusterSecret::generate();
        let code = secret.to_code();
        self.cluster = Some(secret);
        code
    }

    /// Join an existing cluster from its shareable code.
    pub fn join_cluster(&mut self, code: &str) -> Result<()> {
        let secret = ClusterSecret::from_code(code)?;
        self.cluster = Some(secret);
        Ok(())
    }

    /// Load an identity from `path`, or create and persist a new one if the
    /// file does not exist yet.
    pub fn load_or_create(path: impl AsRef<Path>, default_name: impl Into<String>) -> Result<Self> {
        let path = path.as_ref();
        if path.exists() {
            Self::load(path)
        } else {
            let identity = Self::generate(default_name);
            identity.save(path)?;
            Ok(identity)
        }
    }

    /// Load an identity from a JSON file on disk.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let stored: StoredIdentity = serde_json::from_str(&raw)?;

        let secret_bytes = decode_hex_32(&stored.secret_key_hex)
            .ok_or_else(|| CoreError::Identity("invalid secret key encoding".into()))?;
        let signing_key = SigningKey::from_bytes(&secret_bytes);

        let cluster = match stored.cluster_secret_hex {
            Some(hex) => {
                let bytes = decode_hex_32(&hex)
                    .ok_or_else(|| CoreError::Identity("invalid cluster secret".into()))?;
                Some(ClusterSecret(bytes))
            }
            None => None,
        };

        Ok(Self {
            name: stored.name,
            signing_key,
            cluster,
        })
    }

    /// Persist this identity to a JSON file on disk.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let stored = StoredIdentity {
            name: self.name.clone(),
            secret_key_hex: data_encoding::HEXLOWER.encode(&self.secret_key_bytes()),
            cluster_secret_hex: self
                .cluster
                .as_ref()
                .map(|c| data_encoding::HEXLOWER.encode(&c.0)),
        };
        let json = serde_json::to_string_pretty(&stored)?;
        std::fs::write(path, json)?;
        Ok(())
    }
}

/// A 32-byte secret shared by every device in a cluster.
#[derive(Clone, PartialEq, Eq)]
pub struct ClusterSecret([u8; 32]);

impl ClusterSecret {
    /// Generate a cryptographically random cluster secret.
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// Raw secret bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Encode as a shareable, human-typeable code (lowercase base32).
    pub fn to_code(&self) -> String {
        encoder().encode(&self.0)
    }

    /// Parse a cluster code produced by [`ClusterSecret::to_code`].
    pub fn from_code(code: &str) -> Result<Self> {
        let normalized = code.trim().to_ascii_lowercase().replace(['-', ' '], "");
        let bytes = encoder()
            .decode(normalized.as_bytes())
            .map_err(|e| CoreError::Identity(format!("invalid cluster code: {e}")))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| CoreError::Identity("cluster code has wrong length".into()))?;
        Ok(Self(arr))
    }

    /// A stable, non-secret identifier for the cluster, derived by hashing the
    /// secret. Safe to log and to use as a network rendezvous topic.
    pub fn topic_id(&self) -> [u8; 32] {
        let hash = blake3::keyed_hash(&self.0, b"charlysync-cluster-topic-v1");
        *hash.as_bytes()
    }

    /// Proof that the holder knows this cluster secret, bound to one ordered
    /// pair of devices.
    ///
    /// The caller sends `proof(me, them)`; the receiver recomputes
    /// `proof(them, me)` and compares. Binding both ids means a proof captured
    /// by one device cannot be replayed to another, and only devices that
    /// already share the secret can produce one.
    pub fn proof(&self, from_node: &str, to_node: &str) -> String {
        let hash = blake3::keyed_hash(
            &self.0,
            format!("charlysync-auth-v1:{from_node}->{to_node}").as_bytes(),
        );
        data_encoding::HEXLOWER.encode(hash.as_bytes())
    }
}

/// Prefix marking an auth string as a guest proof rather than a cluster one,
/// so the receiver knows which secret to check it against.
pub const GUEST_PROOF_PREFIX: &str = "g:";

/// Mint a random token for a guest invitation, shaped like a cluster code so
/// it reads and types the same way.
pub fn generate_guest_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    encoder().encode(&bytes)
}

/// Proof that the holder knows a guest `token`, bound to one ordered pair of
/// devices exactly like [`ClusterSecret::proof`].
///
/// The token is hashed into the key rather than decoded, so a hand-typed or
/// mangled token still produces a well-formed (just wrong) proof instead of
/// an error.
pub fn guest_proof(token: &str, from_node: &str, to_node: &str) -> String {
    let key = blake3::hash(token.trim().as_bytes());
    let hash = blake3::keyed_hash(
        key.as_bytes(),
        format!("sneakernet-guest-v1:{from_node}->{to_node}").as_bytes(),
    );
    format!(
        "{GUEST_PROOF_PREFIX}{}",
        data_encoding::HEXLOWER.encode(hash.as_bytes())
    )
}

impl std::fmt::Debug for ClusterSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the raw secret; show the derived topic id instead.
        write!(
            f,
            "ClusterSecret(topic={})",
            data_encoding::HEXLOWER.encode(&self.topic_id()[..6])
        )
    }
}

fn decode_hex_32(s: &str) -> Option<[u8; 32]> {
    let bytes = data_encoding::HEXLOWER.decode(s.as_bytes()).ok()?;
    bytes.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_has_stable_node_id() {
        let id = DeviceIdentity::generate("PC-Test");
        assert_eq!(id.node_id(), id.node_id());
        assert_eq!(id.name(), "PC-Test");
        assert!(id.cluster().is_none());
    }

    #[test]
    fn cluster_code_roundtrips() {
        let secret = ClusterSecret::generate();
        let code = secret.to_code();
        let parsed = ClusterSecret::from_code(&code).unwrap();
        assert_eq!(secret, parsed);
        assert_eq!(secret.topic_id(), parsed.topic_id());
    }

    #[test]
    fn cluster_code_is_case_and_dash_insensitive() {
        let secret = ClusterSecret::generate();
        let code = secret.to_code();
        let noisy = format!("  {}-{}  ", code[..8].to_uppercase(), &code[8..]);
        let parsed = ClusterSecret::from_code(&noisy).unwrap();
        assert_eq!(secret, parsed);
    }

    #[test]
    fn identity_persists_and_reloads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.json");

        let mut id = DeviceIdentity::generate("PC-Casa");
        let code = id.create_cluster();
        id.save(&path).unwrap();

        let loaded = DeviceIdentity::load(&path).unwrap();
        assert_eq!(loaded.name(), "PC-Casa");
        assert_eq!(loaded.node_id(), id.node_id());
        assert_eq!(loaded.cluster().unwrap().to_code(), code);
    }
}
