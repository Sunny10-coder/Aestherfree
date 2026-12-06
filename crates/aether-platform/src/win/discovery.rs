//! Installed-application discovery.
//!
//! * Start Menu shortcuts (`*.lnk`) in the per-user and all-users Programs folders.
//!   The shortcut itself is the launch target: `ShellExecuteEx` on a `.lnk` resolves
//!   the real executable, arguments and working directory exactly as Explorer does.
//! * Uninstall registry keys, which catch applications that ship no Start Menu entry.
//!
//! Microsoft Store packages need the WinRT package APIs; this build reports that as
//! unsupported instead of pretending, and the launcher simply does not list them.

use std::path::{Path, PathBuf};

use aether_apps::{AppSource, Discovered};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};

/// Store (MSIX) discovery status for this build.
pub fn installed_store_packages_supported() -> bool {
    false
}

fn programs_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(programdata) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(programdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    dirs
}

fn walk_shortcuts(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_shortcuts(&path, out, depth + 1);
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

/// Shortcuts found on this machine.
pub fn start_menu_apps() -> Vec<Discovered> {
    let mut links = Vec::new();
    for dir in programs_dirs() {
        walk_shortcuts(&dir, &mut links, 0);
    }
    let mut seen = std::collections::BTreeSet::new();
    links
        .into_iter()
        .filter(|p| seen.insert(p.to_string_lossy().to_lowercase()))
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().to_string();
            // Shortcuts to uninstallers and documentation are not applications.
            let lower = name.to_lowercase();
            if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
                return None;
            }
            Some(Discovered {
                name,
                target: path,
                args: Vec::new(),
                source: AppSource::StartMenu,
                icon: None,
                aumid: None,
            })
        })
        .collect()
}

fn wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn reg_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    unsafe {
        let mut key = HKEY::default();
        let sub = wide_owned(subkey);
        // Registry APIs return WIN32_ERROR; 0 is ERROR_SUCCESS.
        if RegOpenKeyExW(root, sub.as_pcwstr(), 0, KEY_READ, &mut key).0 != 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let mut kind = Default::default();
        let name = wide_owned(value);
        let status = RegQueryValueExW(
            key,
            name.as_pcwstr(),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        if status.0 != 0 {
            return None;
        }
        // REG_SZ / REG_EXPAND_SZ only.
        if kind != REG_SZ {
            return None;
        }
        Some(wide(&buf))
    }
}

struct WideString(Vec<u16>);

impl WideString {
    fn as_pcwstr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

fn wide_owned(s: &str) -> WideString {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    WideString(v)
}

fn enumerate_uninstall(root: HKEY, prefix: &str, out: &mut Vec<Discovered>) {
    unsafe {
        let mut root_key = HKEY::default();
        let sub = wide_owned(prefix);
        if RegOpenKeyExW(root, sub.as_pcwstr(), 0, KEY_READ, &mut root_key).0 != 0 {
            return;
        }
        let mut index = 0u32;
        loop {
            let mut name = [0u16; 256];
            let mut name_len = name.len() as u32;
            let status = RegEnumKeyExW(
                root_key,
                index,
                PWSTR(name.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if status.0 != 0 {
                break;
            }
            index += 1;
            let key_name = wide(&name[..name_len as usize]);
            let full = format!("{prefix}\\{key_name}");
            let Some(display) = reg_string(root, &full, "DisplayName") else {
                continue;
            };
            if display.trim().is_empty() {
                continue;
            }
            let icon = reg_string(root, &full, "DisplayIcon").unwrap_or_default();
            // DisplayIcon is "path.exe,0" or "path.exe"; strip the icon index.
            let exe_path = icon
                .split(',')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .to_string();
            let target =
                if exe_path.to_lowercase().ends_with(".exe") && Path::new(&exe_path).exists() {
                    PathBuf::from(&exe_path)
                } else {
                    // Without a usable icon path there is nothing safe to launch, so the
                    // entry is skipped rather than guessed.
                    continue;
                };
            out.push(Discovered {
                name: display,
                target,
                args: Vec::new(),
                source: AppSource::Registry,
                icon: if icon.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(icon))
                },
                aumid: None,
            });
        }
        let _ = RegCloseKey(root_key);
    }
}

/// Registry applications from both machine hives plus the user hive.
pub fn registry_apps() -> Vec<Discovered> {
    let mut out = Vec::new();
    for (root, prefix) in [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ] {
        enumerate_uninstall(root, prefix, &mut out);
    }
    out
}

/// Everything this build can discover, merged and de-duplicated by the catalog.
pub fn discover_installed() -> Vec<Discovered> {
    let mut all = start_menu_apps();
    all.extend(registry_apps());
    all
}
