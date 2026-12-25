use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use crate::tr;
use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, engine::general_purpose::URL_SAFE_NO_PAD as B64URL, Engine};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::env;
use std::fs;
use std::path::Path;

const SECRET_PREFIX: &str = "enc:v1:";
type HmacSha256 = Hmac<Sha256>;

/// Whether a secret key is available without minting a new one: the
/// `HUNTR_SECRET_KEY`/`ARTEX_SECRET_KEY` env is set, or `<key_dir>/secret.key`
/// exists. Lets startup refuse — rather than mint a fresh key — when the
/// database already holds sealed secrets.
pub fn secret_key_present(key_dir: &Path) -> bool {
    if let Ok(raw) = env::var("HUNTR_SECRET_KEY").or_else(|_| env::var("ARTEX_SECRET_KEY")) {
        if !raw.trim().is_empty() {
            return true;
        }
    }
    key_dir.join("secret.key").exists()
}

/// AES-256-GCM secret box with per-column AAD (`table.column`) — ADR-003.
#[derive(Clone)]
pub struct SecretBox {
    key: [u8; 32],
}

impl SecretBox {
    /// Load or initialize `secret.key` (env `HUNTR_SECRET_KEY` / `ARTEX_SECRET_KEY` > `<key_dir>/secret.key` > generate new).
    pub fn init(key_dir: &Path) -> Result<Self> {
        if let Ok(raw) = env::var("HUNTR_SECRET_KEY").or_else(|_| env::var("ARTEX_SECRET_KEY")) {
            if !raw.trim().is_empty() {
                let key = parse_key32(&raw)?;
                return Ok(Self { key });
            }
        }
        fs::create_dir_all(key_dir)?;
        let path = key_dir.join("secret.key");
        if path.exists() {
            let raw = fs::read_to_string(&path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            let key = parse_key32(&raw)?;
            return Ok(Self { key });
        }
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        let encoded = hex::encode(key);
        fs::write(&path, format!("{}\n", encoded))
            .with_context(|| format!("failed to write {}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(Self { key })
    }

    pub fn from_bytes(key: [u8; 32]) -> Self {
        Self { key }
    }

    /// Seal plaintext with AES-256-GCM and AAD (e.g. `"llm_profiles.api_key"`).
    /// Empty strings remain empty.
    pub fn seal(&self, aad: &str, plaintext: &str) -> Result<String> {
        if plaintext.is_empty() {
            return Ok(String::new());
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| anyhow!("aes init failed: {}", e))?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|e| anyhow!("encrypt {} failed: {}", aad, e))?;

        let mut combined = Vec::with_capacity(12 + ciphertext.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ciphertext);
        Ok(format!("{}{}", SECRET_PREFIX, B64.encode(combined)))
    }

    /// Open ciphertext sealed by `seal`. Plaintext values without `enc:v1:` pass through cleanly.
    pub fn open(&self, aad: &str, value: &str) -> Result<String> {
        if value.is_empty() {
            return Ok(String::new());
        }
        let Some(b64_part) = value.strip_prefix(SECRET_PREFIX) else {
            return Ok(value.to_string());
        };
        let raw = B64
            .decode(b64_part)
            .map_err(|_| anyhow!("decrypt {}: malformed base64", aad))?;
        if raw.len() < 12 + 16 {
            return Err(anyhow!("decrypt {}: truncated ciphertext", aad));
        }
        let (nonce_bytes, ct) = raw.split_at(12);
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| anyhow!("aes init failed: {}", e))?;
        let plain = cipher
            .decrypt(
                Nonce::from_slice(nonce_bytes),
                Payload {
                    msg: ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| anyhow!(tr!("Rahasia tersimpan ({}) tidak bisa dibuka: kunci HUNTR berbeda dari saat disimpan.", "The stored secret ({}) cannot be opened: HUNTR's key differs from when it was saved.", aad)))?;
        String::from_utf8(plain).map_err(|_| anyhow!("decrypt {}: invalid utf-8", aad))
    }

    /// Derive a domain-separated 32-byte subkey via HMAC-SHA256.
    pub fn derive_subkey(&self, domain: &str) -> [u8; 32] {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.key).expect("hmac key");
        mac.update(domain.as_bytes());
        let bytes = mac.finalize().into_bytes();
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        out
    }
}

fn parse_key32(raw: &str) -> Result<[u8; 32]> {
    let s = raw.trim();
    if let Ok(bytes) = hex::decode(s) {
        if bytes.len() == 32 {
            let mut out = [0u8; 32];
            out.copy_from_slice(&bytes);
            return Ok(out);
        }
    }
    if let Ok(bytes) = B64.decode(s) {
        if bytes.len() == 32 {
            let mut out = [0u8; 32];
            out.copy_from_slice(&bytes);
            return Ok(out);
        }
    }
    Err(anyhow!("secret key must be 32 bytes (64 hex chars or base64)"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    pub sub: String,
    pub iat: i64,
    pub exp: i64,
}

/// HS256 JWT signer/verifier for the web panel and REST API.
#[derive(Clone)]
pub struct JwtSigner {
    key: [u8; 32],
}

impl JwtSigner {
    pub fn init(key_dir: &Path) -> Result<Self> {
        fs::create_dir_all(key_dir)?;
        let path = key_dir.join("jwt.key");
        if path.exists() {
            let raw = fs::read_to_string(&path)?;
            let key = parse_key32(&raw)?;
            return Ok(Self { key });
        }
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        fs::write(&path, format!("{}\n", hex::encode(key)))?;
        Ok(Self { key })
    }

    pub fn issue(&self, subject: &str, ttl_hours: i64) -> Result<String> {
        let header = B64URL.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let now = Utc::now();
        let claims = SessionClaims {
            sub: subject.to_string(),
            iat: now.timestamp(),
            exp: (now + Duration::hours(ttl_hours)).timestamp(),
        };
        let payload = B64URL.encode(serde_json::to_vec(&claims)?);
        let signing_input = format!("{}.{}", header, payload);
        let sig = self.sign(&signing_input);
        Ok(format!("{}.{}", signing_input, B64URL.encode(sig)))
    }

    pub fn verify(&self, token: &str) -> Result<SessionClaims> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err(anyhow!("invalid jwt structure"));
        }
        let signing_input = format!("{}.{}", parts[0], parts[1]);
        let expected_sig = self.sign(&signing_input);
        let actual_sig = B64URL
            .decode(parts[2])
            .map_err(|_| anyhow!("invalid jwt signature encoding"))?;
        if actual_sig.len() != expected_sig.len()
            || actual_sig
                .iter()
                .zip(expected_sig.iter())
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                != 0
        {
            return Err(anyhow!("invalid jwt signature"));
        }
        let payload_bytes = B64URL
            .decode(parts[1])
            .map_err(|_| anyhow!("invalid jwt payload"))?;
        let claims: SessionClaims = serde_json::from_slice(&payload_bytes)?;
        if Utc::now().timestamp() > claims.exp {
            return Err(anyhow!("jwt expired"));
        }
        Ok(claims)
    }

    fn sign(&self, data: &str) -> [u8; 32] {
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.key).expect("hmac");
        mac.update(data.as_bytes());
        let bytes = mac.finalize().into_bytes();
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        out
    }
}

pub fn random_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_secret_box_roundtrip_and_aad_binding() {
        let sb = SecretBox::from_bytes([7u8; 32]);
        let sealed = sb.seal("llm_profiles.api_key", "sk-secret-key").unwrap();
        assert!(sealed.starts_with("enc:v1:"));
        assert_eq!(sb.open("llm_profiles.api_key", &sealed).unwrap(), "sk-secret-key");
        // Moving ciphertext to another column/AAD must fail authentication
        assert!(sb.open("task_credentials.password", &sealed).is_err());
    }

    #[test]
    fn test_jwt_issue_and_verify() {
        let tmp = tempfile::tempdir().unwrap();
        let signer = JwtSigner::init(tmp.path()).unwrap();
        let token = signer.issue("admin", 24).unwrap();
        let claims = signer.verify(&token).unwrap();
        assert_eq!(claims.sub, "admin");
        assert!(signer.verify(&format!("{}x", token)).is_err());
    }
}
