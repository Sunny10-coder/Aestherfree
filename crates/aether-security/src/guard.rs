//! Archive guards, clipboard policy and the encrypted secret store.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::vault::{Vault, VaultError};

/// Limits applied before any archive entry is written to disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BombLimits {
    /// Maximum uncompressed:compressed ratio.
    pub max_ratio: u64,
    /// Maximum total uncompressed bytes for one extraction.
    pub max_total_bytes: u64,
    pub max_entries: usize,
    pub max_path_depth: usize,
}

impl Default for BombLimits {
    fn default() -> Self {
        Self {
            max_ratio: 200,
            max_total_bytes: 16 * 1024 * 1024 * 1024,
            max_entries: 200_000,
            max_path_depth: 32,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BombError {
    Ratio {
        ratio: u64,
        limit: u64,
    },
    Size {
        bytes: u64,
        limit: u64,
    },
    TooManyEntries {
        count: usize,
        limit: usize,
    },
    TooDeep {
        depth: usize,
        limit: usize,
    },
    /// The entry path would escape the extraction root.
    Unsafe(String),
}

impl std::fmt::Display for BombError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BombError::Ratio { ratio, limit } => {
                write!(f, "compression ratio {ratio}:1 exceeds the {limit}:1 limit")
            }
            BombError::Size { bytes, limit } => {
                write!(
                    f,
                    "archive expands to {bytes} bytes, above the {limit} byte limit"
                )
            }
            BombError::TooManyEntries { count, limit } => {
                write!(f, "archive has {count} entries, above the {limit} limit")
            }
            BombError::TooDeep { depth, limit } => {
                write!(f, "entry path depth {depth} exceeds {limit}")
            }
            BombError::Unsafe(p) => write!(f, "unsafe archive entry path: {p}"),
        }
    }
}

impl std::error::Error for BombError {}

/// Pre-flight check for an archive before extraction.
pub fn check_archive(
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    entry_count: usize,
    limits: BombLimits,
) -> Result<(), BombError> {
    if uncompressed_bytes > limits.max_total_bytes {
        return Err(BombError::Size {
            bytes: uncompressed_bytes,
            limit: limits.max_total_bytes,
        });
    }
    if entry_count > limits.max_entries {
        return Err(BombError::TooManyEntries {
            count: entry_count,
            limit: limits.max_entries,
        });
    }
    if compressed_bytes > 0 {
        let ratio = uncompressed_bytes / compressed_bytes.max(1);
        if ratio > limits.max_ratio {
            return Err(BombError::Ratio {
                ratio,
                limit: limits.max_ratio,
            });
        }
    }
    Ok(())
}

/// Resolve an archive entry inside the extraction root, rejecting traversal,
/// absolute paths, drive letters and NTFS alternate data streams.
pub fn extraction_target(
    root: &Path,
    entry_name: &str,
    limits: BombLimits,
) -> Result<PathBuf, BombError> {
    let depth = entry_name
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
        .count();
    if depth > limits.max_path_depth {
        return Err(BombError::TooDeep {
            depth,
            limit: limits.max_path_depth,
        });
    }
    // Strip a single leading "./" that some archivers emit.
    let cleaned = entry_name.trim_start_matches("./");
    aether_files::path::safe_join(root, cleaned).map_err(|e| BombError::Unsafe(e.to_string()))
}

/// Clipboard classification, so a copied password is not archived into history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipClass {
    Normal,
    Sensitive,
}

pub fn classify(text: &str) -> ClipClass {
    let t = text.trim();
    if t.is_empty() {
        return ClipClass::Normal;
    }
    let lower = t.to_lowercase();
    let markers = [
        "password=",
        "password:",
        "passwd=",
        "api_key",
        "apikey",
        "secret=",
        "bearer ",
        "-----begin",
        "private key",
        "ssh-rsa",
        "ssh-ed25519",
        "ghp_",
        "sk-",
        "xoxb-",
    ];
    if markers.iter().any(|m| lower.contains(m)) {
        return ClipClass::Sensitive;
    }
    // A bare 13-19 digit number that passes Luhn is probably a card number.
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 13
        && digits.len() <= 19
        && digits.len()
            == t.chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .count()
        && luhn(&digits)
    {
        return ClipClass::Sensitive;
    }
    ClipClass::Normal
}

fn luhn(digits: &str) -> bool {
    let mut sum = 0u32;
    let mut double = false;
    for c in digits.chars().rev() {
        let Some(d) = c.to_digit(10) else {
            return false;
        };
        let mut v = d;
        if double {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
        double = !double;
    }
    sum % 10 == 0
}

/// Whether a clipboard item may enter history.
pub fn should_store(text: &str, skip_sensitive: bool) -> bool {
    if text.is_empty() || text.len() > 64 * 1024 {
        return false;
    }
    !(skip_sensitive && classify(text) == ClipClass::Sensitive)
}

/// Single-line, length-capped preview for the clipboard widget.
pub fn preview(text: &str) -> String {
    let first_line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut out: String = first_line.chars().take(120).collect();
    if first_line.chars().count() > 120 {
        out.push('…');
    }
    out
}

/// Named secrets, sealed at rest.
pub trait SecretStore {
    fn set(&mut self, key: &str, value: &[u8]) -> Result<(), VaultError>;
    fn get(&self, key: &str) -> Option<Vec<u8>>;
    fn remove(&mut self, key: &str) -> bool;
    fn keys(&self) -> Vec<String>;
}

/// JSON map of hex-encoded values, sealed with the vault. The file on disk never
/// contains a usable secret without the passphrase.
pub struct EncryptedSecretStore {
    vault: Vault,
    path: PathBuf,
    passphrase: String,
    entries: BTreeMap<String, String>,
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

impl EncryptedSecretStore {
    pub fn open(
        vault: Vault,
        path: PathBuf,
        passphrase: impl Into<String>,
    ) -> Result<Self, VaultError> {
        let passphrase = passphrase.into();
        let entries = if path.exists() {
            let plain = vault.open_file(&path, &passphrase)?;
            serde_json::from_slice(&plain).map_err(|e| VaultError::Io(e.to_string()))?
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            vault,
            path,
            passphrase,
            entries,
        })
    }

    pub fn save(&self) -> Result<(), VaultError> {
        let plain = serde_json::to_vec(&self.entries).map_err(|e| VaultError::Io(e.to_string()))?;
        self.vault.seal_file(&self.path, &self.passphrase, &plain)
    }
}

impl SecretStore for EncryptedSecretStore {
    fn set(&mut self, key: &str, value: &[u8]) -> Result<(), VaultError> {
        self.entries.insert(key.to_string(), to_hex(value));
        self.save()
    }

    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.entries.get(key).and_then(|v| from_hex(v))
    }

    fn remove(&mut self, key: &str) -> bool {
        let removed = self.entries.remove(key).is_some();
        if removed {
            let _ = self.save();
        }
        removed
    }

    fn keys(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultParams;

    #[test]
    fn normal_archives_pass_and_bombs_are_refused() {
        let limits = BombLimits::default();
        assert_eq!(check_archive(1_000, 50_000, 100, limits), Ok(()));
        assert!(matches!(
            check_archive(1, 1_000_000, 1, limits),
            Err(BombError::Ratio { .. })
        ));
        assert!(matches!(
            check_archive(1_000, limits.max_total_bytes + 1, 1, limits),
            Err(BombError::Size { .. })
        ));
        assert!(matches!(
            check_archive(1_000, 2_000, limits.max_entries + 1, limits),
            Err(BombError::TooManyEntries { .. })
        ));
    }

    #[test]
    fn extraction_paths_cannot_escape_the_root() {
        let root = Path::new("/tmp/extract");
        let limits = BombLimits::default();
        assert!(extraction_target(root, "docs/readme.txt", limits).is_ok());
        assert!(extraction_target(root, "../evil.exe", limits).is_err());
        assert!(extraction_target(root, "/etc/passwd", limits).is_err());
        assert!(extraction_target(root, "a/../../b", limits).is_err());
        let deep = "a/".repeat(40) + "f.txt";
        assert!(matches!(
            extraction_target(root, &deep, limits),
            Err(BombError::TooDeep { .. })
        ));
    }

    #[test]
    fn clipboard_classification_catches_secrets() {
        assert_eq!(classify("hello world"), ClipClass::Normal);
        assert_eq!(classify("password=hunter2"), ClipClass::Sensitive);
        assert_eq!(
            classify("-----BEGIN OPENSSH PRIVATE KEY-----"),
            ClipClass::Sensitive
        );
        assert_eq!(classify("ghp_abcdefghijklmnop"), ClipClass::Sensitive);
        // A valid Luhn 16-digit number is treated as a card number.
        assert_eq!(classify("4111 1111 1111 1111"), ClipClass::Sensitive);
        assert_eq!(classify("1234 5678 9012 3456"), ClipClass::Normal);
        assert!(should_store("normal text", true));
        assert!(!should_store("password=hunter2", true));
        assert!(should_store("password=hunter2", false));
        assert!(!should_store("", true));
        assert!(!should_store(&"x".repeat(100_000), true));
    }

    #[test]
    fn previews_are_single_line_and_capped() {
        assert_eq!(preview("first line\nsecond"), "first line");
        let long = "a".repeat(300);
        let p = preview(&long);
        assert!(p.chars().count() <= 121);
        assert!(p.ends_with('…'));
        assert_eq!(preview("\n\n  \nhello"), "hello");
    }

    #[test]
    fn secret_store_persists_encrypted() {
        let dir = std::env::temp_dir().join(format!("aether-secrets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secrets.enc");
        let vault = Vault::new(VaultParams::testing());
        let mut store =
            EncryptedSecretStore::open(vault.clone(), path.clone(), "store-passphrase").unwrap();
        store.set("github-token", b"ghp_secret_value").unwrap();
        store.set("smtp-password", b"smtp-pass").unwrap();
        assert_eq!(store.get("github-token").unwrap(), b"ghp_secret_value");
        assert_eq!(store.keys().len(), 2);

        let on_disk = std::fs::read(&path).unwrap();
        assert!(
            !on_disk.windows(4).any(|w| w == b"ghp_"),
            "secrets must be sealed at rest"
        );

        let reopened =
            EncryptedSecretStore::open(vault.clone(), path.clone(), "store-passphrase").unwrap();
        assert_eq!(reopened.get("github-token").unwrap(), b"ghp_secret_value");

        // Wrong passphrase cannot open the store at all.
        assert!(EncryptedSecretStore::open(vault, path.clone(), "wrong-passphrase").is_err());

        let mut store = reopened;
        assert!(store.remove("smtp-password"));
        assert!(!store.remove("smtp-password"));
        assert_eq!(store.keys(), vec!["github-token".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
