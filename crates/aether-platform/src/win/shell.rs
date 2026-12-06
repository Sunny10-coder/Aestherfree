//! Shell integration: hotkeys, AppBar work-area reservation, window queries, DPI.
//!
//! AETHER never terminates Explorer and never patches system DLLs. The optional
//! "replace the Windows taskbar" mode is implemented as a normal AppBar, exactly like
//! a third-party toolbar, and the original work area is restored by the watchdog.

use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::Result as WinResult;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmIsCompositionEnabled, DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsZoomed, SystemParametersInfoW, GWL_STYLE, SPI_GETWORKAREA,
    SPI_SETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_THICKFRAME,
};

/// Identifier for a registered global hotkey.
pub type HotkeyId = i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppBarEdge {
    Bottom,
    Top,
    Left,
    Right,
}

impl AppBarEdge {
    fn raw(self) -> u32 {
        match self {
            AppBarEdge::Bottom => ABE_BOTTOM,
            AppBarEdge::Top => ABE_TOP,
            AppBarEdge::Left => ABE_LEFT,
            AppBarEdge::Right => ABE_RIGHT,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub class_name: String,
    pub rect: RECT,
    pub maximized: bool,
    /// A window that covers a whole monitor and has no resize border.
    pub covers_monitor: bool,
}

#[derive(Default)]
pub struct ShellState {
    hotkeys: Vec<HotkeyId>,
    appbar: Option<(HWND, RECT)>,
    original_work_area: Option<RECT>,
}

fn wide_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

impl ShellState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a global hotkey (e.g. Alt+Space for the launcher).
    pub fn register_hotkey(
        &mut self,
        hwnd: HWND,
        id: HotkeyId,
        modifiers: HOT_KEY_MODIFIERS,
        vk: u32,
    ) -> WinResult<()> {
        unsafe { RegisterHotKey(hwnd, id, modifiers, vk)? };
        self.hotkeys.push(id);
        Ok(())
    }

    pub fn unregister_all(&mut self, hwnd: HWND) {
        for id in self.hotkeys.drain(..) {
            let _ = unsafe { UnregisterHotKey(hwnd, id) };
        }
    }

    /// Reserve screen space for a dock by becoming an AppBar, as a third-party toolbar
    /// does. `thickness` is in physical pixels.
    pub fn reserve_appbar(
        &mut self,
        hwnd: HWND,
        edge: AppBarEdge,
        thickness: u32,
    ) -> Result<(), String> {
        unsafe {
            let mut data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            // Remember the work area so the watchdog can restore it exactly.
            let mut original = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut original as *mut RECT as *mut core::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            self.original_work_area = Some(original);

            SHAppBarMessage(ABM_NEW, &mut data);
            data.uEdge = edge.raw();
            data.rc = original;
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            match edge {
                AppBarEdge::Bottom => data.rc.top = data.rc.bottom - thickness as i32,
                AppBarEdge::Top => data.rc.bottom = data.rc.top + thickness as i32,
                AppBarEdge::Left => data.rc.right = data.rc.left + thickness as i32,
                AppBarEdge::Right => data.rc.left = data.rc.right - thickness as i32,
            }
            SHAppBarMessage(ABM_SETPOS, &mut data);
            self.appbar = Some((hwnd, data.rc));
            Ok(())
        }
    }

    /// Remove the AppBar and restore the work area the user had before.
    pub fn release_appbar(&mut self, hwnd: HWND) {
        unsafe {
            let mut data = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            if self.appbar.is_some() {
                SHAppBarMessage(ABM_REMOVE, &mut data);
            }
            if let Some(original) = self.original_work_area.take() {
                let mut rect = original;
                let _ = SystemParametersInfoW(
                    SPI_SETWORKAREA,
                    0,
                    Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                );
            }
            self.appbar = None;
        }
    }

    pub fn has_appbar(&self) -> bool {
        self.appbar.is_some()
    }

    /// Current foreground window, or `None` when the desktop itself has focus.
    pub fn foreground(&self) -> Option<WindowInfo> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return None;
            }
            Some(read_window(hwnd))
        }
    }

    /// Is the foreground window a fullscreen (borderless covering) application?
    /// This drives dock auto-hide and the gaming profile.
    pub fn foreground_is_fullscreen(&self) -> bool {
        let Some(info) = self.foreground() else {
            return false;
        };
        let style = unsafe { GetWindowLongW(hwnd_from_isize(info.hwnd), GWL_STYLE) } as u32;
        let has_frame = style & WS_THICKFRAME.0 != 0;
        info.covers_monitor && !has_frame
    }

    pub fn work_area(&self) -> Option<RECT> {
        let mut rect = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        ok.is_ok().then_some(rect)
    }

    /// DPI scale for a window (1.0 = 96 DPI).
    pub fn dpi_scale(&self, hwnd: HWND) -> f32 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }

    pub fn composition_enabled(&self) -> bool {
        unsafe {
            DwmIsCompositionEnabled()
                .map(|b| b.as_bool())
                .unwrap_or(false)
        }
    }

    /// Ask DWM for immersive dark title bars on a window we own.
    pub fn set_dark_titlebar(&self, hwnd: HWND, dark: bool) -> WinResult<()> {
        let value = windows::Win32::Foundation::BOOL::from(dark);
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &value as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<windows::Win32::Foundation::BOOL>() as u32,
            )
        }
    }

    /// Named marker used by the watchdog, with a timestamp.
    pub fn write_heartbeat(&self, path: &std::path::Path) -> std::io::Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        std::fs::write(path, format!("running {now}"))
    }
}

fn hwnd_from_isize(value: isize) -> HWND {
    HWND(value as *mut core::ffi::c_void)
}

fn read_window(hwnd: HWND) -> WindowInfo {
    let mut title_buf = [0u16; 512];
    let mut class_buf = [0u16; 256];
    unsafe {
        let _ = GetWindowTextW(hwnd, &mut title_buf);
        let _ = GetClassNameW(hwnd, &mut class_buf);
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let maximized = IsZoomed(hwnd).as_bool();
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        WindowInfo {
            hwnd: hwnd.0 as isize,
            pid,
            title: wide_to_string(&title_buf),
            class_name: wide_to_string(&class_buf),
            rect,
            maximized,
            covers_monitor: width >= 1920 && height >= 1080,
        }
    }
}
