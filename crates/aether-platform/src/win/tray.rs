//! Notification-area icon and its context menu.
//!
//! The tray icon is how AETHER stays reachable after the launcher is hidden: left
//! click toggles the panel, right click opens a menu with the diagnostics file and a
//! quit item. It is created with the shell32 `Shell_NotifyIcon` API — the same one
//! every native tray application uses — and removed in `Drop`, so a crash-free exit
//! never leaves a ghost icon behind.

use windows::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON,
};

/// Commands the tray menu can return.
pub mod command {
    pub const SHOW: u32 = 1;
    pub const NEXT_PRESET: u32 = 2;
    pub const OPEN_DIAGNOSTICS: u32 = 3;
    pub const OPEN_LOGS: u32 = 4;
    pub const RELOAD_APPS: u32 = 5;
    pub const QUIT: u32 = 6;
}

const ICON_ID: u32 = 1;

pub struct TrayIcon {
    hwnd: HWND,
    added: bool,
}

impl TrayIcon {
    /// Add the icon. Returns `None` when the shell refuses (a locked-down session);
    /// the launcher then simply runs without a tray entry rather than failing.
    pub fn install(hwnd: HWND, callback_message: u32, tip: &str) -> Option<Self> {
        let icon = unsafe { LoadIconW(HINSTANCE(std::ptr::null_mut()), IDI_APPLICATION) }
            .unwrap_or_default();
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: callback_message,
            hIcon: icon,
            ..Default::default()
        };
        let units: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
        data.szTip[..units.len()].copy_from_slice(&units);
        let mut tray = Self { hwnd, added: false };
        tray.added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
        if tray.added {
            tray.update_tip(tip);
        }
        tray.added.then_some(tray)
    }

    pub fn update_tip(&self, tip: &str) {
        if !self.added {
            return;
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        let units: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
        data.szTip[..units.len()].copy_from_slice(&units);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.added
    }

    pub fn remove(&mut self) {
        if !self.added {
            return;
        }
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
        self.added = false;
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn append(menu: windows::Win32::UI::WindowsAndMessaging::HMENU, id: u32, label: &str) {
    let text = wide(label);
    unsafe {
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            id as usize,
            windows::core::PCWSTR(text.as_ptr()),
        );
    }
}

/// Show the context menu at the cursor and return the chosen command, if any.
pub fn show_menu(hwnd: HWND, preset_label: &str) -> Option<u32> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        append(menu, command::SHOW, "Show launcher");
        append(menu, command::NEXT_PRESET, preset_label);
        append(menu, command::RELOAD_APPS, "Rescan applications");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        append(menu, command::OPEN_DIAGNOSTICS, "Open diagnostics");
        append(menu, command::OPEN_LOGS, "Open log folder");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        append(menu, command::QUIT, "Quit AETHER");

        // Documented requirement: the owning window must be foreground or the menu
        // will not dismiss when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let value = chosen.0 as u32;
        (value != 0).then_some(value)
    }
}
