//! # AETHER Extensions
//!
//! Declarative manifests, a strict permission model, and a JSON-lines IPC protocol for
//! executable plugins hosted out of process. A plugin can extend the launcher, add a
//! search provider, convert files, provide previews, host cloud storage, add widgets,
//! ship themes/icon packs, expose automation actions or read hardware sensors — but it
//! can never do any of that without declaring the permission and running in its own
//! process with a timeout.

pub mod manifest;
pub mod runner;

use std::path::{Path, PathBuf};

pub use manifest::{
    CommandDef, Manifest, ManifestError, Permission, PermissionKind, PluginKind, HOST_API_VERSION,
};
pub use runner::{PluginError, PluginHost, PluginTransport, Request, Response};

#[derive(Clone, Debug)]
pub struct InstalledExtension {
    pub manifest: Manifest,
    pub directory: PathBuf,
    pub enabled: bool,
    /// Why the extension was rejected, when it was.
    pub problem: Option<String>,
}

/// Manifests live at `<extensions>/<id>/manifest.json`.
pub const MANIFEST_FILE: &str = "manifest.json";

/// Scan an extensions directory. Invalid manifests are reported, not silently dropped,
/// so Settings can explain why an extension did not load.
pub fn discover(root: &Path) -> Vec<InstalledExtension> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let file = dir.join(MANIFEST_FILE);
        if !file.is_file() {
            continue;
        }
        match std::fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str::<Manifest>(&text).map_err(|e| e.to_string()))
        {
            Ok(manifest) => {
                let problem = manifest.validate().err().map(|e| e.to_string());
                out.push(InstalledExtension {
                    enabled: problem.is_none(),
                    manifest,
                    directory: dir,
                    problem,
                });
            }
            Err(err) => {
                out.push(InstalledExtension {
                    manifest: Manifest {
                        id: dir
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string(),
                        name: dir
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string(),
                        version: "0.0.0".into(),
                        api_version: 0,
                        kind: PluginKind::Command,
                        description: String::new(),
                        permissions: Vec::new(),
                        entry: None,
                        commands: Vec::new(),
                    },
                    directory: dir,
                    enabled: false,
                    problem: Some(format!("unreadable manifest: {err}")),
                });
            }
        }
    }
    out.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("aether-ext-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_manifest(root: &Path, folder: &str, body: &str) {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST_FILE), body).unwrap();
    }

    #[test]
    fn discovers_valid_and_reports_invalid() {
        let t = TempDir::new("discover");
        write_manifest(
            &t.0,
            "good",
            r#"{"id":"acme.good","name":"Good","version":"1.0.0","api_version":1,"kind":"theme"}"#,
        );
        write_manifest(
            &t.0,
            "bad",
            r#"{"id":"Bad ID","name":"Bad","version":"1.0.0","api_version":1,"kind":"theme"}"#,
        );
        write_manifest(&t.0, "broken", "{ not json");
        let found = discover(&t.0);
        assert_eq!(found.len(), 3);
        let good = found.iter().find(|e| e.manifest.id == "acme.good").unwrap();
        assert!(good.enabled && good.problem.is_none());
        let bad = found.iter().find(|e| e.manifest.id == "Bad ID").unwrap();
        assert!(!bad.enabled);
        assert!(bad
            .problem
            .as_deref()
            .unwrap()
            .contains("invalid extension id"));
        let broken = found
            .iter()
            .find(|e| e.directory.ends_with("broken"))
            .unwrap();
        assert!(!broken.enabled);
        assert!(broken.problem.as_deref().unwrap().contains("unreadable"));
    }

    #[test]
    fn missing_directory_is_not_an_error() {
        assert!(discover(Path::new("/nonexistent/aether-extensions")).is_empty());
    }

    #[test]
    fn version_compatibility_example_set() {
        // A mini "marketplace" where one entry targets a newer API than this host.
        let old_api = Manifest {
            id: "acme.future".into(),
            name: "Future".into(),
            version: "2.0.0".into(),
            api_version: HOST_API_VERSION + 1,
            kind: PluginKind::Theme,
            description: String::new(),
            permissions: vec![],
            entry: None,
            commands: vec![],
        };
        assert!(matches!(
            old_api.validate(),
            Err(ManifestError::ApiMismatch { .. })
        ));
    }
}
