//! End-to-end encryption for folder contents stored in the S3 bucket.
//!
//! A single user-chosen master passphrase (kept in the OS credential store,
//! never in config) is stretched into one key per folder with BLAKE3's
//! derive_key, so folders can be shared/rotated independently. File contents
//! are sealed with XChaCha20-Poly1305; the 24-byte random nonce is prepended
//! to the ciphertext. File *names* stay in the clear so the bucket remains
//! browsable — only contents are protected.

use std::path::Path;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;

use crate::error::{CoreError, Result};

/// Nonce length for XChaCha20-Poly1305.
const NONCE_LEN: usize = 24;

/// Derive the 32-byte encryption key for one folder from the master
/// passphrase. The folder id (shared across devices) is part of the context
/// so every device derives the same key.
pub fn folder_key(master: &str, folder_id: &str) -> [u8; 32] {
    let context = format!("charlysync e2e v1 folder {folder_id}");
    blake3::derive_key(&context, master.as_bytes())
}

fn crypto_err(context: &str) -> CoreError {
    CoreError::Config(format!(
        "{context}: wrong E2E key or corrupted data"
    ))
}

/// Seal `plaintext` with the folder key: `nonce || ciphertext+tag`.
pub fn encrypt(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut nonce = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce);
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext)
        .map_err(|_| crypto_err("encrypt"))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Open a sealed blob produced by [`encrypt`].
pub fn decrypt(key: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < NONCE_LEN {
        return Err(crypto_err("decrypt"));
    }
    let (nonce, ct) = sealed.split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(XNonce::from_slice(nonce), ct)
        .map_err(|_| crypto_err("decrypt"))
}

/// Encrypt a file on disk into `dest`.
pub async fn encrypt_file(key: &[u8; 32], src: &Path, dest: &Path) -> Result<()> {
    let data = tokio::fs::read(src).await?;
    let sealed = encrypt(key, &data)?;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(dest, sealed).await?;
    Ok(())
}

/// Decrypt a sealed file into `dest` (atomically, via a temp file).
pub async fn decrypt_file(key: &[u8; 32], src: &Path, dest: &Path) -> Result<()> {
    let sealed = tokio::fs::read(src).await?;
    let data = decrypt(key, &sealed)?;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = dest.with_extension("charlytmp");
    tokio::fs::write(&tmp, &data).await?;
    tokio::fs::rename(&tmp, dest).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_wrong_key() {
        let key = folder_key("mi clave maestra", "folder1");
        let sealed = encrypt(&key, b"contenido secreto").unwrap();
        assert_ne!(&sealed[NONCE_LEN..], b"contenido secreto".as_slice());
        assert_eq!(decrypt(&key, &sealed).unwrap(), b"contenido secreto");

        let other = folder_key("otra clave", "folder1");
        assert!(decrypt(&other, &sealed).is_err());
        // Same master, different folder -> different key.
        let sibling = folder_key("mi clave maestra", "folder2");
        assert!(decrypt(&sibling, &sealed).is_err());
    }

    #[test]
    fn derivation_is_deterministic() {
        assert_eq!(folder_key("m", "f"), folder_key("m", "f"));
        assert_ne!(folder_key("m", "f"), folder_key("m", "g"));
    }
}
