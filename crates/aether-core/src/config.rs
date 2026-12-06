//! Versioned, portable configuration.
//!
//! Config is JSON (human readable, diffable, trivially exportable). Every section
//! has serde defaults, so an older file missing a newer section still loads. Writes
//! are atomic: a crash mid-save never leaves a truncated config behind.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

use crate::CONFIG_VERSION;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreference {
    System,
    Dark,
    Light,
    HighContrast,
}

impl Default for ThemePreference {
    fn default() -> Self {
        ThemePreference::System
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum DockEdge {
    Bottom,
    Top,
    Left,
    Right,
}

impl Default for DockEdge {
    fn default() -> Self {
        DockEdge::Bottom
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateChannel {
    Stable,
    Preview,
}

impl Default for UpdateChannel {
    fn default() -> Self {
        UpdateChannel::Stable
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub start_with_windows: bool,
    pub language: String,
    pub portable_mode: bool,
    pub remember_window_positions: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            language: "system".into(),
            portable_mode: false,
            remember_window_positions: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub theme: ThemePreference,
    /// Preset id from `aether_glass::Preset`. Unknown ids fall back to liquid-glass.
    pub material: String,
    pub reduced_motion: bool,
    pub accent_from_wallpaper: bool,
    /// Custom accent as `#rrggbb`, used when `accent_from_wallpaper` is false.
    pub accent: String,
    pub ui_scale: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            material: "liquid-glass".into(),
            reduced_motion: false,
            accent_from_wallpaper: true,
            accent: "#78a8ff".into(),
            ui_scale: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Launcher {
    pub hotkey: String,
    pub max_results: usize,
    pub search_files: bool,
    pub use_everything: bool,
    pub include_store_apps: bool,
    pub web_providers: Vec<String>,
    pub aliases: std::collections::BTreeMap<String, String>,
    pub full_screen_grid: bool,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".into(),
            max_results: 12,
            search_files: true,
            use_everything: true,
            include_store_apps: true,
            web_providers: vec!["duckduckgo".into(), "wikipedia".into()],
            aliases: Default::default(),
            full_screen_grid: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ViewMode {
    Details,
    List,
    Grid,
    Miller,
    Tree,
}

impl Default for ViewMode {
    fn default() -> Self {
        ViewMode::Details
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct FileManager {
    pub default_view: ViewMode,
    pub show_hidden: bool,
    pub confirm_delete: bool,
    pub permanent_delete: bool,
    pub preview_enabled: bool,
    pub restore_workspace: bool,
    pub max_parallel_transfers: usize,
    pub favorites: Vec<String>,
}

impl Default for FileManager {
    fn default() -> Self {
        Self {
            default_view: ViewMode::Details,
            show_hidden: false,
            confirm_delete: true,
            permanent_delete: false,
            preview_enabled: true,
            restore_workspace: true,
            max_parallel_transfers: 2,
            favorites: Default::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Dock {
    pub enabled: bool,
    pub edge: DockEdge,
    pub monitor: String,
    pub auto_hide: bool,
    pub hide_on_fullscreen: bool,
    pub icon_size: f32,
    pub magnification: bool,
    pub pinned: Vec<String>,
    pub show_clock: bool,
    pub show_media: bool,
    pub per_monitor: bool,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            enabled: true,
            edge: DockEdge::Bottom,
            monitor: "primary".into(),
            auto_hide: true,
            hide_on_fullscreen: true,
            icon_size: 44.0,
            magnification: true,
            pinned: Default::default(),
            show_clock: true,
            show_media: true,
            per_monitor: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Notch {
    pub enabled: bool,
    pub monitor: String,
    pub idle_width: f32,
    pub show_media: bool,
    pub show_transfers: bool,
    pub show_battery: bool,
    pub show_timers: bool,
    pub reserve_space: bool,
}

impl Default for Notch {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor: "primary".into(),
            idle_width: 180.0,
            show_media: true,
            show_transfers: true,
            show_battery: true,
            show_timers: true,
            // The notch never steals desktop space by default.
            reserve_space: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetPlacement {
    pub id: String,
    pub monitor: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub surface: String,
}

impl Default for WidgetPlacement {
    fn default() -> Self {
        Self {
            id: String::new(),
            monitor: "primary".into(),
            x: 40.0,
            y: 40.0,
            w: 240.0,
            h: 140.0,
            surface: "desktop".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Widgets {
    pub enabled: Vec<String>,
    pub placements: Vec<WidgetPlacement>,
    pub suspend_when_hidden: bool,
    pub min_poll_ms: u64,
    pub reduce_poll_in_battery_saver: bool,
}

impl Default for Widgets {
    fn default() -> Self {
        Self {
            enabled: Default::default(),
            placements: Default::default(),
            suspend_when_hidden: true,
            min_poll_ms: 1000,
            reduce_poll_in_battery_saver: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct TaskManager {
    pub refresh_ms: u64,
    pub show_signature: bool,
    pub confirm_end_task: bool,
    pub group_applications: bool,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self {
            refresh_ms: 1000,
            show_signature: true,
            confirm_end_task: true,
            group_applications: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Windows {
    pub snap_layouts_enabled: bool,
    pub always_on_top_hotkey: String,
    pub workspace_restore: bool,
    pub edge_gestures: bool,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            snap_layouts_enabled: true,
            always_on_top_hotkey: "Ctrl+Alt+T".into(),
            workspace_restore: true,
            edge_gestures: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Automation {
    pub enabled: bool,
    pub emergency_disabled: bool,
    pub allow_shell_commands: bool,
    pub max_runs_per_minute: u32,
    pub rules: Vec<crate::config::AutomationRule>,
}

impl Default for Automation {
    fn default() -> Self {
        Self {
            enabled: false,
            emergency_disabled: false,
            allow_shell_commands: false,
            max_runs_per_minute: 30,
            rules: Default::default(),
        }
    }
}

/// A single automation rule as persisted. Kept intentionally simple so the engine
/// can validate it strictly before anything executes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AutomationRule {
    pub name: String,
    pub enabled: bool,
    pub trigger: String,
    pub action: String,
    pub argument: String,
}

impl Default for AutomationRule {
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: false,
            trigger: String::new(),
            action: String::new(),
            argument: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Extensions {
    pub enabled: Vec<String>,
    pub allow_executable_plugins: bool,
    pub plugin_timeout_ms: u64,
    pub require_signature: bool,
}

impl Default for Extensions {
    fn default() -> Self {
        Self {
            enabled: Default::default(),
            allow_executable_plugins: false,
            plugin_timeout_ms: 2000,
            require_signature: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Privacy {
    pub telemetry: bool,
    pub redact_logs: bool,
    pub clipboard_history_size: usize,
    pub clipboard_skip_sensitive: bool,
    pub excluded_paths: Vec<String>,
    pub diagnostics_opt_in: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            telemetry: false,
            redact_logs: true,
            clipboard_history_size: 100,
            clipboard_skip_sensitive: true,
            excluded_paths: Default::default(),
            diagnostics_opt_in: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Performance {
    pub target_fps: u32,
    pub lazy_extension_loading: bool,
    pub max_idle_cpu_percent: f32,
    pub capture_backdrop: bool,
    pub backdrop_fps_cap: u32,
    pub gpu_preference: String,
}

impl Default for Performance {
    fn default() -> Self {
        Self {
            target_fps: 144,
            lazy_extension_loading: true,
            max_idle_cpu_percent: 0.5,
            capture_backdrop: true,
            // Backdrop refresh is independent of the UI loop and far cheaper.
            backdrop_fps_cap: 30,
            gpu_preference: "auto".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Updates {
    pub channel: UpdateChannel,
    pub auto_check: bool,
    pub last_check_unix: u64,
    pub signature_public_key: String,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            auto_check: true,
            last_check_unix: 0,
            signature_public_key: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AetherConfig {
    pub version: u32,
    pub general: General,
    pub appearance: Appearance,
    pub launcher: Launcher,
    pub file_manager: FileManager,
    pub dock: Dock,
    pub notch: Notch,
    pub widgets: Widgets,
    pub task_manager: TaskManager,
    pub windows: Windows,
    pub automation: Automation,
    pub extensions: Extensions,
    pub privacy: Privacy,
    pub performance: Performance,
    pub updates: Updates,
}

impl Default for AetherConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            general: General::default(),
            appearance: Appearance::default(),
            launcher: Launcher::default(),
            file_manager: FileManager::default(),
            dock: Dock::default(),
            notch: Notch::default(),
            widgets: Widgets::default(),
            task_manager: TaskManager::default(),
            windows: Windows::default(),
            automation: Automation::default(),
            extensions: Extensions::default(),
            privacy: Privacy::default(),
            performance: Performance::default(),
            updates: Updates::default(),
        }
    }
}

/// Result of loading configuration, including a non-fatal warning when the on-disk
/// file had to be repaired or migrated.
#[derive(Debug)]
pub struct Loaded {
    pub config: AetherConfig,
    pub warning: Option<String>,
}

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
    Parse(String),
    UnsupportedVersion(u32),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "config io error: {e}"),
            ConfigError::Parse(e) => write!(f, "config parse error: {e}"),
            ConfigError::UnsupportedVersion(v) => {
                write!(f, "config version {v} is newer than this build")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl AetherConfig {
    /// Load, migrating older versions. A corrupt file is preserved with a `.bak`
    /// suffix and defaults are returned rather than refusing to start.
    pub fn load(path: &Path) -> Result<Loaded, ConfigError> {
        let raw = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Loaded {
                    config: Self::default(),
                    warning: None,
                })
            }
            Err(e) => return Err(ConfigError::Io(e)),
        };
        let mut value: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                let backup = path.with_extension("json.bak");
                let _ = std::fs::rename(path, &backup);
                return Ok(Loaded {
                    config: Self::default(),
                    warning: Some(format!(
                        "config was corrupt ({e}); backed up to {}",
                        backup.display()
                    )),
                });
            }
        };
        let from_version = value.get("version").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if from_version > CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion(from_version));
        }
        let migrated = migrate(&mut value, from_version);
        let config: AetherConfig =
            serde_json::from_value(value).map_err(|e| ConfigError::Parse(e.to_string()))?;
        Ok(Loaded {
            config,
            warning: migrated.map(|from| format!("migrated config from version {from}")),
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(ConfigError::Io)?;
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| ConfigError::Parse(e.to_string()))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json.as_bytes()).map_err(ConfigError::Io)?;
        // Rename is atomic within a volume; on Windows the destination must be gone.
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&tmp, path).map_err(ConfigError::Io)?;
        }
        Ok(())
    }

    /// Clamp obviously invalid user values instead of letting them reach the renderer.
    pub fn sanitize(&mut self) {
        self.performance.target_fps = self.performance.target_fps.clamp(60, 144);
        self.performance.backdrop_fps_cap = self.performance.backdrop_fps_cap.clamp(1, 60);
        self.dock.icon_size = self.dock.icon_size.clamp(24.0, 96.0);
        self.notch.idle_width = self.notch.idle_width.clamp(80.0, 420.0);
        self.appearance.ui_scale = self.appearance.ui_scale.clamp(0.75, 2.5);
        self.launcher.max_results = self.launcher.max_results.clamp(1, 100);
        self.widgets.min_poll_ms = self.widgets.min_poll_ms.max(250);
        self.file_manager.max_parallel_transfers =
            self.file_manager.max_parallel_transfers.clamp(1, 8);
        self.extensions.plugin_timeout_ms = self.extensions.plugin_timeout_ms.clamp(100, 30_000);
        if self.privacy.telemetry {
            // Telemetry is not implemented in this build; never claim it is on.
            self.privacy.telemetry = false;
        }
    }
}

/// Structural migrations. Version 0 is the pre-release layout where dock settings
/// lived under `appearance`.
fn migrate(value: &mut serde_json::Value, from: u32) -> Option<u32> {
    if from >= CONFIG_VERSION {
        return None;
    }
    if from == 0 {
        if let Some(obj) = value.as_object_mut() {
            if let Some(appearance) = obj.get_mut("appearance").and_then(|a| a.as_object_mut()) {
                if let Some(dock) = appearance.remove("dock") {
                    obj.entry("dock").or_insert(dock);
                }
            }
            obj.insert("version".into(), serde_json::json!(CONFIG_VERSION));
        }
    }
    Some(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aether-cfg-{}-{name}.json", std::process::id()))
    }

    #[test]
    fn defaults_round_trip_through_disk() {
        let path = temp_path("roundtrip");
        let mut cfg = AetherConfig::default();
        cfg.dock.icon_size = 52.0;
        cfg.launcher
            .aliases
            .insert("ff".into(), "firefox.exe".into());
        cfg.save(&path).unwrap();
        let loaded = AetherConfig::load(&path).unwrap();
        assert_eq!(loaded.config, cfg);
        assert!(loaded.warning.is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_sections_get_defaults() {
        let path = temp_path("partial");
        std::fs::write(&path, r#"{"version":1,"dock":{"icon_size":60.0}}"#).unwrap();
        let loaded = AetherConfig::load(&path).unwrap();
        assert_eq!(loaded.config.dock.icon_size, 60.0);
        assert_eq!(loaded.config.appearance.material, "liquid-glass");
        assert!(!loaded.config.privacy.telemetry);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_returned() {
        let path = temp_path("corrupt");
        std::fs::write(&path, "{ this is not json").unwrap();
        let loaded = AetherConfig::load(&path).unwrap();
        assert!(loaded.warning.unwrap().contains("corrupt"));
        assert!(path.with_extension("json.bak").exists());
        let _ = std::fs::remove_file(path.with_extension("json.bak"));
    }

    #[test]
    fn version_zero_migrates_dock_section() {
        let path = temp_path("migrate");
        std::fs::write(
            &path,
            r#"{"version":0,"appearance":{"theme":"dark","dock":{"icon_size":38.0}}}"#,
        )
        .unwrap();
        let loaded = AetherConfig::load(&path).unwrap();
        assert_eq!(loaded.config.dock.icon_size, 38.0);
        assert_eq!(loaded.config.version, CONFIG_VERSION);
        assert!(loaded.warning.is_some());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn future_version_is_refused() {
        let path = temp_path("future");
        std::fs::write(&path, r#"{"version":99}"#).unwrap();
        assert!(matches!(
            AetherConfig::load(&path),
            Err(ConfigError::UnsupportedVersion(99))
        ));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sanitize_clamps_out_of_range_values() {
        let mut cfg = AetherConfig::default();
        cfg.performance.target_fps = 1000;
        cfg.dock.icon_size = 400.0;
        cfg.privacy.telemetry = true;
        cfg.sanitize();
        assert_eq!(cfg.performance.target_fps, 144);
        assert_eq!(cfg.dock.icon_size, 96.0);
        assert!(!cfg.privacy.telemetry);
    }

    #[test]
    fn unknown_keys_are_rejected_within_sections() {
        let path = temp_path("unknown");
        std::fs::write(&path, r#"{"version":1,"dock":{"bogus_key":1}}"#).unwrap();
        assert!(AetherConfig::load(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
