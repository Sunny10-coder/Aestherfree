//! # AETHER Security
//!
//! The pieces that keep a desktop companion trustworthy:
//!
//! * `vault` — real authenticated encryption (AES-256-GCM + Argon2id) for the private
//!   file vault and stored credentials.
//! * `guard` — archive bomb/traversal protection, clipboard classification so copied
//!   passwords never enter history, and an encrypted secret store.
//!
//! There is no telemetry, no cloud dependency and no network code in this crate.

pub mod guard;
pub mod vault;

pub use guard::{
    check_archive, classify, extraction_target, preview, should_store, BombError, BombLimits,
    ClipClass, EncryptedSecretStore, SecretStore,
};
pub use vault::{Vault, VaultError, VaultParams, MAGIC, MIN_PASSPHRASE};

/// The security posture this build commits to, surfaced verbatim in Settings > Privacy
/// so the documentation and the application cannot drift apart.
pub const POSTURE: &[&str] = &[
    "Core features work offline; no account or subscription is required.",
    "No telemetry is collected or sent.",
    "Captured desktop content is used only on the GPU and never uploaded or written to disk.",
    "Extensions run out of process with declared, non-wildcard permissions.",
    "The vault uses AES-256-GCM with an Argon2id-derived key; it is real encryption.",
    "The application runs as a standard user; elevation is per-operation only.",
    "Logs are redacted before they are written.",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posture_is_documented_and_specific() {
        assert!(POSTURE.len() >= 6);
        let joined = POSTURE.join(" ");
        assert!(joined.contains("offline"));
        assert!(joined.contains("AES-256-GCM"));
        assert!(joined.contains("never uploaded"));
        // The claim that matters most must not be hedged.
        assert!(!joined
            .to_lowercase()
            .contains("password-protected interface"));
    }
}
