//! Authenticated encryption for the private vault and stored credentials.
//!
//! Format: `AETHV1` magic, 16-byte salt, 12-byte nonce, AES-256-GCM ciphertext. The
//! key is derived with Argon2id at OWASP's minimum parameters. This is real
//! encryption — the vault is unreadable without the passphrase, unlike a
//! "password-protected" UI that only hides a folder.

use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::Argon2;
use zeroize::Zeroizing;

pub const MAGIC: &[u8; 6] = b"AETHV1";
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const MIN_PASSPHRASE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultParams {
    /// Argon2id memory cost in KiB.
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for VaultParams {
    fn default() -> Self {
        // OWASP baseline for Argon2id: 19 MiB, t=2, p=1.
        Self {
            memory_kib: 19_456,
            iterations: 2,
            parallelism: 1,
        }
    }
}

impl VaultParams {
    /// Reduced cost for unit tests only; never used by the application.
    pub fn testing() -> Self {
        Self {
            memory_kib: 64,
            iterations: 1,
            parallelism: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultError {
    PassphraseTooShort,
    BadMagic,
    Truncated,
    DecryptFailed,
    KeyDerivation(String),
    Io(String),
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VaultError::PassphraseTooShort => {
                write!(f, "passphrase must be at least {MIN_PASSPHRASE} characters")
            }
            VaultError::BadMagic => write!(f, "not an AETHER vault file"),
            VaultError::Truncated => write!(f, "vault file is truncated"),
            VaultError::DecryptFailed => write!(f, "wrong passphrase or corrupted vault"),
            VaultError::KeyDerivation(e) => write!(f, "key derivation failed: {e}"),
            VaultError::Io(e) => write!(f, "vault io error: {e}"),
        }
    }
}

impl std::error::Error for VaultError {}

#[derive(Clone, Debug)]
pub struct Vault {
    pub params: VaultParams,
}

impl Default for Vault {
    fn default() -> Self {
        Self {
            params: VaultParams::default(),
        }
    }
}

fn derive(
    passphrase: &str,
    salt: &[u8],
    params: VaultParams,
) -> Result<Zeroizing<[u8; 32]>, VaultError> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(VaultError::PassphraseTooShort);
    }
    let argon_params = argon2::Params::new(
        params.memory_kib,
        params.iterations,
        params.parallelism,
        None,
    )
    .map_err(|e| VaultError::KeyDerivation(e.to_string()))?;
    let argon = Argon2::new(
        argon2::Algorithm::Argon2id,
        argon2::Version::V0x13,
        argon_params,
    );
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|e| VaultError::KeyDerivation(e.to_string()))?;
    Ok(key)
}

impl Vault {
    pub fn new(params: VaultParams) -> Self {
        Self { params }
    }

    pub fn seal(&self, passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, VaultError> {
        let mut salt = [0u8; SALT_LEN];
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut salt);
        OsRng.fill_bytes(&mut nonce_bytes);
        let key = derive(passphrase, &salt, self.params)?;
        let cipher = Aes256Gcm::new_from_slice(key.as_ref())
            .map_err(|e| VaultError::KeyDerivation(e.to_string()))?;
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext)
            .map_err(|_| VaultError::DecryptFailed)?;
        let mut out = Vec::with_capacity(MAGIC.len() + SALT_LEN + NONCE_LEN + ciphertext.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&salt);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    pub fn open(&self, passphrase: &str, sealed: &[u8]) -> Result<Vec<u8>, VaultError> {
        let header = MAGIC.len() + SALT_LEN + NONCE_LEN;
        if sealed.len() < header + 16 {
            return Err(VaultError::Truncated);
        }
        if &sealed[..MAGIC.len()] != MAGIC {
            return Err(VaultError::BadMagic);
        }
        let salt = &sealed[MAGIC.len()..MAGIC.len() + SALT_LEN];
        let nonce = &sealed[MAGIC.len() + SALT_LEN..header];
        let ciphertext = &sealed[header..];
        let key = derive(passphrase, salt, self.params)?;
        let cipher = Aes256Gcm::new_from_slice(key.as_ref())
            .map_err(|e| VaultError::KeyDerivation(e.to_string()))?;
        cipher
            .decrypt(Nonce::from_slice(nonce), ciphertext)
            .map_err(|_| VaultError::DecryptFailed)
    }

    pub fn seal_file(
        &self,
        path: &std::path::Path,
        passphrase: &str,
        plaintext: &[u8],
    ) -> Result<(), VaultError> {
        let sealed = self.seal(passphrase, plaintext)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| VaultError::Io(e.to_string()))?;
        }
        std::fs::write(path, sealed).map_err(|e| VaultError::Io(e.to_string()))
    }

    pub fn open_file(
        &self,
        path: &std::path::Path,
        passphrase: &str,
    ) -> Result<Vec<u8>, VaultError> {
        let data = std::fs::read(path).map_err(|e| VaultError::Io(e.to_string()))?;
        self.open(passphrase, &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> Vault {
        Vault::new(VaultParams::testing())
    }

    #[test]
    fn round_trip_recovers_plaintext() {
        let v = vault();
        let sealed = v
            .seal("correct horse battery", b"top secret notes")
            .unwrap();
        assert!(sealed.starts_with(MAGIC));
        assert!(
            !sealed.windows(4).any(|w| w == b"top "),
            "ciphertext must not contain plaintext"
        );
        assert_eq!(
            v.open("correct horse battery", &sealed).unwrap(),
            b"top secret notes"
        );
    }

    #[test]
    fn wrong_passphrase_fails_authentication() {
        let v = vault();
        let sealed = v.seal("passphrase-one", b"data").unwrap();
        assert_eq!(
            v.open("passphrase-two", &sealed),
            Err(VaultError::DecryptFailed)
        );
    }

    #[test]
    fn tampering_is_detected() {
        let v = vault();
        let mut sealed = v.seal("passphrase-one", b"important data").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert_eq!(
            v.open("passphrase-one", &sealed),
            Err(VaultError::DecryptFailed)
        );

        let mut header = v.seal("passphrase-one", b"x").unwrap();
        header[MAGIC.len() + 2] ^= 0xFF; // corrupt the salt
        assert_eq!(
            v.open("passphrase-one", &header),
            Err(VaultError::DecryptFailed)
        );
    }

    #[test]
    fn short_passphrases_are_refused() {
        let v = vault();
        assert_eq!(v.seal("short", b"x"), Err(VaultError::PassphraseTooShort));
    }

    #[test]
    fn malformed_files_are_rejected() {
        let v = vault();
        assert_eq!(
            v.open("passphrase-one", b"nope"),
            Err(VaultError::Truncated)
        );
        let mut bad = vec![0u8; 64];
        bad[..6].copy_from_slice(b"NOTAES");
        assert_eq!(v.open("passphrase-one", &bad), Err(VaultError::BadMagic));
    }

    #[test]
    fn each_seal_uses_a_fresh_salt_and_nonce() {
        let v = vault();
        let a = v.seal("passphrase-one", b"same").unwrap();
        let b = v.seal("passphrase-one", b"same").unwrap();
        assert_ne!(a, b, "deterministic ciphertext would leak equality");
        assert_eq!(
            v.open("passphrase-one", &a).unwrap(),
            v.open("passphrase-one", &b).unwrap()
        );
    }

    #[test]
    fn files_round_trip() {
        let v = vault();
        let path = std::env::temp_dir().join(format!("aether-vault-{}.bin", std::process::id()));
        v.seal_file(&path, "file-passphrase", b"contents").unwrap();
        let on_disk = std::fs::read(&path).unwrap();
        assert!(!on_disk.windows(8).any(|w| w == b"contents"));
        assert_eq!(v.open_file(&path, "file-passphrase").unwrap(), b"contents");
        let _ = std::fs::remove_file(&path);
    }
}
