use super::MAX_BACKUP_BYTES;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const ENCRYPTED_BACKUP_FORMAT: &str = "qzyrium-backup-encrypted";
const ENCRYPTED_BACKUP_VERSION: u32 = 1;
const ENCRYPTED_BACKUP_AAD: &[u8] = b"qzyrium-backup-encrypted:v1";
const PBKDF2_ITERATIONS: u32 = 600_000;
const MIN_PBKDF2_ITERATIONS: u32 = 100_000;
const MAX_PBKDF2_ITERATIONS: u32 = 2_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EncryptedBackupEnvelope {
    format: String,
    version: u32,
    kdf: String,
    iterations: u32,
    cipher: String,
    salt: String,
    nonce: String,
    ciphertext: String,
}

/// Returns `true` if `raw_json` is a Qzyrium password-encrypted backup envelope.
pub fn is_encrypted_backup_json(raw_json: &str) -> bool {
    if raw_json.len() > MAX_BACKUP_BYTES || !raw_json.contains(ENCRYPTED_BACKUP_FORMAT) {
        return false;
    }
    serde_json::from_str::<Value>(raw_json)
        .ok()
        .and_then(|v| v.get("format")?.as_str().map(|s| s == ENCRYPTED_BACKUP_FORMAT))
        .unwrap_or(false)
}

/// Encrypt a plain Qzyrium backup JSON string with `password` using PBKDF2-HMAC-SHA256
/// (600,000 iterations) + AES-256-GCM with authenticated format metadata.
pub fn encrypt_backup_json(plaintext_json: &str, password: &str) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
    use ring::pbkdf2;
    use ring::rand::{SecureRandom, SystemRandom};
    use std::num::NonZeroU32;

    if password.is_empty() {
        bail!("Backup encryption password must not be empty");
    }
    if plaintext_json.len() > MAX_BACKUP_BYTES {
        bail!("Backup JSON exceeds 100 MiB size limit");
    }

    let rng = SystemRandom::new();
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut salt)
        .map_err(|_| anyhow::anyhow!("OS CSPRNG failed while generating backup salt"))?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| anyhow::anyhow!("OS CSPRNG failed while generating backup nonce"))?;

    let mut key_bytes = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(PBKDF2_ITERATIONS).expect("non-zero PBKDF2 iterations"),
        &salt,
        password.as_bytes(),
        &mut key_bytes,
    );

    let unbound_res = UnboundKey::new(&AES_256_GCM, &key_bytes);
    key_bytes.fill(0);
    std::hint::black_box(&key_bytes);
    let unbound = unbound_res
        .map_err(|_| anyhow::anyhow!("Failed to initialize AES-256-GCM key"))?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext_json.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(ENCRYPTED_BACKUP_AAD), &mut in_out)
        .map_err(|_| anyhow::anyhow!("Failed to encrypt backup payload"))?;

    let envelope = EncryptedBackupEnvelope {
        format: ENCRYPTED_BACKUP_FORMAT.to_string(),
        version: ENCRYPTED_BACKUP_VERSION,
        kdf: "pbkdf2-hmac-sha256".to_string(),
        iterations: PBKDF2_ITERATIONS,
        cipher: "aes-256-gcm".to_string(),
        salt: B64.encode(salt),
        nonce: B64.encode(nonce_bytes),
        ciphertext: B64.encode(in_out),
    };
    Ok(serde_json::to_string_pretty(&envelope)?)
}

/// Decrypt a password-encrypted Qzyrium backup envelope back into plain backup JSON.
pub fn decrypt_backup_json(raw_json: &str, password: &str) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
    use ring::pbkdf2;
    use std::num::NonZeroU32;

    if raw_json.len() > MAX_BACKUP_BYTES {
        bail!("Backup JSON exceeds 100 MiB size limit");
    }
    if password.is_empty() {
        bail!("Encrypted backup requires a password");
    }
    let env: EncryptedBackupEnvelope =
        serde_json::from_str(raw_json).context("Invalid encrypted Qzyrium backup format")?;
    if env.format != ENCRYPTED_BACKUP_FORMAT || env.version != ENCRYPTED_BACKUP_VERSION {
        bail!("Unsupported encrypted backup format or version");
    }
    if env.kdf != "pbkdf2-hmac-sha256" || env.cipher != "aes-256-gcm" {
        bail!("Unsupported encrypted backup cipher or KDF");
    }
    if !(MIN_PBKDF2_ITERATIONS..=MAX_PBKDF2_ITERATIONS).contains(&env.iterations) {
        bail!("Invalid PBKDF2 iteration count in encrypted backup");
    }
    let salt = B64
        .decode(env.salt.trim())
        .context("Invalid base64 salt in encrypted backup")?;
    if salt.len() != 16 {
        bail!("Invalid salt length in encrypted backup");
    }
    let nonce_vec = B64
        .decode(env.nonce.trim())
        .context("Invalid base64 nonce in encrypted backup")?;
    let nonce_arr: [u8; 12] = nonce_vec
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid nonce length in encrypted backup"))?;
    let mut ciphertext = B64
        .decode(env.ciphertext.trim())
        .context("Invalid base64 ciphertext in encrypted backup")?;
    if ciphertext.len() > MAX_BACKUP_BYTES {
        bail!("Encrypted backup payload exceeds 100 MiB size limit");
    }

    let mut key_bytes = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(env.iterations).expect("validated non-zero iterations"),
        &salt,
        password.as_bytes(),
        &mut key_bytes,
    );

    let unbound_res = UnboundKey::new(&AES_256_GCM, &key_bytes);
    key_bytes.fill(0);
    std::hint::black_box(&key_bytes);
    let unbound = unbound_res
        .map_err(|_| anyhow::anyhow!("Failed to initialize AES-256-GCM key"))?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_arr);

    let plain = key
        .open_in_place(nonce, Aad::from(ENCRYPTED_BACKUP_AAD), &mut ciphertext)
        .map_err(|_| anyhow::anyhow!("Incorrect backup password or corrupted encrypted backup"))?;
    String::from_utf8(plain.to_vec()).context("Decrypted backup is not valid UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encrypted_backup_roundtrip_wrong_password_and_tamper_rejected() {
        let plain = r#"{"format":"qzyrium-backup","version":1,"settings":{},"profiles":[]}"#;
        assert!(!is_encrypted_backup_json(plain));
        assert!(encrypt_backup_json(plain, "").is_err());

        let enc = encrypt_backup_json(plain, "correct-horse-battery-staple").unwrap();
        assert!(is_encrypted_backup_json(&enc));
        assert!(!enc.contains("qzyrium-backup\","));

        let dec = decrypt_backup_json(&enc, "correct-horse-battery-staple").unwrap();
        assert_eq!(dec, plain);

        // Empty or wrong password must fail cleanly
        assert!(decrypt_backup_json(&enc, "").is_err());
        let wrong_err = decrypt_backup_json(&enc, "wrong-password").unwrap_err();
        assert!(wrong_err.to_string().contains("Incorrect backup password"));

        // Tampered ciphertext must fail authentication tag verification
        let mut parsed: Value = serde_json::from_str(&enc).unwrap();
        let mut ct = parsed["ciphertext"].as_str().unwrap().to_string();
        let flip = if ct.starts_with('A') { 'B' } else { 'A' };
        ct.replace_range(0..1, &flip.to_string());
        parsed["ciphertext"] = json!(ct);
        let tampered = serde_json::to_string(&parsed).unwrap();
        assert!(decrypt_backup_json(&tampered, "correct-horse-battery-staple").is_err());
    }
}
