use aes_gcm::{
  aead::{Aead, KeyInit},
  Aes256Gcm, Nonce,
};
use base64::Engine as _;
use rand::RngCore;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

const KEYCHAIN_SERVICE: &str = "com.musehub.desktop.masterkey";
const KEYCHAIN_ACCOUNT: &str = "muse-hub-aes256";
const ENC_PREFIX: &str = "enc:v1:";

static MASTER_KEY: OnceLock<[u8; 32]> = OnceLock::new();

fn read_keychain_key() -> Option<[u8; 32]> {
  #[cfg(target_os = "macos")]
  {
    let output = Command::new("/usr/bin/security")
      .args([
        "find-generic-password",
        "-s",
        KEYCHAIN_SERVICE,
        "-a",
        KEYCHAIN_ACCOUNT,
        "-w",
      ])
      .output()
      .ok()?;
    if !output.status.success() {
      return None;
    }
    let b64 = String::from_utf8(output.stdout).ok()?.trim().to_string();
    let raw = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    if raw.len() == 32 {
      let mut key = [0u8; 32];
      key.copy_from_slice(&raw);
      return Some(key);
    }
  }
  None
}

fn write_keychain_key(key: &[u8; 32]) -> bool {
  #[cfg(target_os = "macos")]
  {
    let b64 = base64::engine::general_purpose::STANDARD.encode(key);
    if let Ok(status) = Command::new("/usr/bin/security")
      .args([
        "add-generic-password",
        "-U",
        "-s",
        KEYCHAIN_SERVICE,
        "-a",
        KEYCHAIN_ACCOUNT,
        "-w",
        &b64,
      ])
      .status()
    {
      return status.success();
    }
  }
  let _ = key;
  false
}

pub fn init_master_key(app_data_dir: &Path) -> Result<(), String> {
  if MASTER_KEY.get().is_some() {
    return Ok(());
  }

  if let Some(key) = read_keychain_key() {
    let _ = MASTER_KEY.set(key);
    return Ok(());
  }

  let key_file = app_data_dir.join(".master.key");
  if key_file.exists() {
    if let Ok(content) = std::fs::read_to_string(&key_file) {
      if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(content.trim()) {
        if raw.len() == 32 {
          let mut key = [0u8; 32];
          key.copy_from_slice(&raw);
          let _ = write_keychain_key(&key);
          let _ = MASTER_KEY.set(key);
          return Ok(());
        }
      }
    }
  }

  let mut key = [0u8; 32];
  rand::rngs::OsRng.fill_bytes(&mut key);

  let stored_in_keychain = write_keychain_key(&key);
  if !stored_in_keychain {
    let b64 = base64::engine::general_purpose::STANDARD.encode(key);
    std::fs::write(&key_file, b64).map_err(|e| format!("Failed writing master key file: {e}"))?;
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      let _ = std::fs::set_permissions(&key_file, std::fs::Permissions::from_mode(0o600));
    }
  }

  let _ = MASTER_KEY.set(key);
  Ok(())
}

fn get_key() -> Result<[u8; 32], String> {
  MASTER_KEY
    .get()
    .copied()
    .ok_or_else(|| "Master encryption key not initialized".to_string())
}

pub fn encrypt_secret(plaintext: &str) -> Result<String, String> {
  if plaintext.is_empty() {
    return Ok(String::new());
  }
  if plaintext.starts_with(ENC_PREFIX) {
    return Ok(plaintext.to_string());
  }
  let key = get_key()?;
  let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Cipher init failed: {e}"))?;
  let mut nonce_bytes = [0u8; 12];
  rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
  let nonce = Nonce::from_slice(&nonce_bytes);
  let ciphertext = cipher
    .encrypt(nonce, plaintext.as_bytes())
    .map_err(|e| format!("Encrypt failed: {e}"))?;

  let mut combined = Vec::with_capacity(12 + ciphertext.len());
  combined.extend_from_slice(&nonce_bytes);
  combined.extend_from_slice(&ciphertext);
  let b64 = base64::engine::general_purpose::STANDARD.encode(combined);
  Ok(format!("{ENC_PREFIX}{b64}"))
}

pub fn decrypt_secret(stored: &str) -> Result<String, String> {
  if stored.is_empty() {
    return Ok(String::new());
  }
  let Some(b64) = stored.strip_prefix(ENC_PREFIX) else {
    return Ok(stored.to_string());
  };
  let key = get_key()?;
  let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Cipher init failed: {e}"))?;
  let raw = base64::engine::general_purpose::STANDARD
    .decode(b64)
    .map_err(|e| format!("Base64 decode failed: {e}"))?;
  if raw.len() < 13 {
    return Err("Corrupted encrypted secret".to_string());
  }
  let nonce = Nonce::from_slice(&raw[..12]);
  let plaintext = cipher
    .decrypt(nonce, &raw[12..])
    .map_err(|e| format!("Decrypt failed: {e}"))?;
  String::from_utf8(plaintext).map_err(|e| format!("UTF-8 decode failed: {e}"))
}
