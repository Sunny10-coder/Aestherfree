//! The launcher: a real Win32 popup hosting the DirectComposition glass surface,
//! a DirectWrite text pass and a message loop.
//!
//! Behaviour, all of it interactive:
//!
//! * typing filters the ranked application list; Up/Down/Home/End/PageUp/PageDown and
//!   the mouse wheel move the selection; Enter or a click opens it through
//!   `ShellExecute`, so shortcuts, documents and folders all behave like Explorer;
//! * if the query is a path that exists, an "Open …" row is offered first;
//! * Esc hides the panel, the configured hotkey toggles it, Ctrl+Q quits;
//! * Ctrl+P cycles the twelve glass presets and persists the choice;
//! * the tray icon reopens the panel, exposes diagnostics and quits.
//!
//! Robustness: a lost D3D11 device is rebuilt transparently, and after two failures
//! the process switches to the WARP software rasteriser rather than dying.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use aether_core::{AetherConfig, Spring, SpringState};
use aether_glass::material::{GlassMaterial, Preset};
use aether_glass::material_for_id;
use aether_glass::optics::{GlassMode, GlassUniforms};
use aether_search::{Candidate, Kind, Ranker};

use windows::core::{Result as WinResult, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11ShaderResourceView};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_BACK, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME,
    VK_MENU, VK_NEXT, VK_P, VK_PRIOR, VK_Q, VK_R, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowRect, IsWindowVisible, KillTimer, LoadCursorW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SetForegroundWindow, SetTimer, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, IDC_ARROW, MB_ICONERROR, MB_OK, MSG,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CHAR,
    WM_CREATE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SIZE, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::cli::LaunchOptions;
use crate::diagnostics::Diagnostics;
use crate::hotkey::{self, Hotkey};
use crate::win::actions;
use crate::win::backdrop::DesktopCapture;
use crate::win::device::{device_lost, GpuContext};
use crate::win::discovery::discover_installed;
use crate::win::glass::GlassPipeline;
use crate::win::selftest::{self, WindowReport};
use crate::win::shell::ShellState;
use crate::win::text::{TextRenderer, TextStyle, Tone};
use crate::win::tray::{self, TrayIcon};

/// Panel size in DIPs before DPI scaling.
const PANEL_WIDTH_DIP: f32 = 720.0;
const PANEL_HEIGHT_DIP: f32 = 470.0;
/// Results shown at once.
const VISIBLE_ROWS: usize = 7;
/// Frame pacing: 16 ms is ~60 Hz and matches the composition swap chain's vsync.
const FRAME_INTERVAL_MS: u32 = 16;
const RENDER_TIMER: usize = 1;
const HOTKEY_TOGGLE: i32 = 1;
/// Startup application discovery is capped so ranking stays instant.
const MAX_CANDIDATES: usize = 2_000;
/// Tray icon callback message.
const TRAY_CALLBACK: u32 = WM_APP + 1;
/// Row geometry in DIPs.
const ROW_TOP: f32 = 96.0;
const ROW_HEIGHT: f32 = 52.0;
/// How long a launch error stays in the footer.
const STATUS_HOLD_SECS: f32 = 5.0;

/// One launchable item discovered at startup.
#[derive(Clone, Debug)]
struct Entry {
    title: String,
    subtitle: String,
    target: PathBuf,
    args: Vec<String>,
}

/// What activating a row does.
#[derive(Clone, Debug)]
enum Action {
    /// Launch a discovered entry.
    Entry(usize),
    /// Open a path the user typed.
    Path(PathBuf),
}

#[derive(Clone, Debug)]
struct Row {
    title: String,
    subtitle: String,
    action: Action,
}

struct SelftestState {
    target_frames: u32,
    frames: u32,
    report: Option<PathBuf>,
    finished: bool,
}

struct Launcher {
    hwnd: HWND,
    gpu: GpuContext,
    glass: GlassPipeline,
    capture: DesktopCapture,
    text: TextRenderer,
    rtv: ID3D11RenderTargetView,
    fallback_backdrop: ID3D11ShaderResourceView,
    material: GlassMaterial,
    width: u32,
    height: u32,
    dpi: f32,
    shown_at: Instant,
    last_frame: Instant,
    reveal: SpringState,
    reveal_spring: Spring,
    reduced_motion: bool,
    luminance: f32,
    query: String,
    entries: Vec<Entry>,
    candidates: Vec<Candidate>,
    rows: Vec<Row>,
    selected: usize,
    ranker: Ranker,
    hotkey: Hotkey,
    hotkey_label: Option<String>,
    hotkey_fallback_used: bool,
    tray: Option<TrayIcon>,
    software: bool,
    rebuilds: u32,
    config: AetherConfig,
    config_path: PathBuf,
    diag: Diagnostics,
    data_root: PathBuf,
    errors: Vec<String>,
    status: Option<(String, Instant)>,
    failure_reported: bool,
    selftest: Option<SelftestState>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_config(root: &std::path::Path) -> (AetherConfig, PathBuf, Option<String>) {
    let path = aether_core::paths::config_file(root);
    match AetherConfig::load(&path) {
        Ok(loaded) => (loaded.config, path, loaded.warning),
        Err(error) => (
            AetherConfig::default(),
            path,
            Some(format!("config could not be loaded: {error}")),
        ),
    }
}

fn modifiers_of(hk: &Hotkey) -> HOT_KEY_MODIFIERS {
    let mut modifiers = MOD_NOREPEAT;
    if hk.ctrl {
        modifiers |= MOD_CONTROL;
    }
    if hk.alt {
        modifiers |= MOD_ALT;
    }
    if hk.shift {
        modifiers |= MOD_SHIFT;
    }
    if hk.win {
        modifiers |= MOD_WIN;
    }
    modifiers
}

/// Expand a typed path: strips quotes, resolves `%VAR%` and `~`.
fn typed_path(query: &str) -> Option<PathBuf> {
    let trimmed = query.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_env(trimmed);
    let path = PathBuf::from(expanded);
    path.exists().then_some(path)
}

fn expand_env(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                out.push_str(&rest[..start]);
                match std::env::var(name) {
                    Ok(value) => out.push_str(&value),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

impl Launcher {
    fn new(hwnd: HWND) -> WinResult<Self> {
        let dpi = {
            let raw = unsafe { GetDpiForWindow(hwnd) };
            if raw == 0 {
                1.0
            } else {
                raw as f32 / 96.0
            }
        };
        let mut client = RECT::default();
        unsafe { GetClientRect(hwnd, &mut client)? };
        let width = (client.right - client.left).max(1) as u32;
        let height = (client.bottom - client.top).max(1) as u32;

        let options = OPTIONS.with(|cell| cell.borrow().clone());
        let root = crate::data_root();
        let diag = Diagnostics::new(&root).map_err(|_| windows::core::Error::from(E_FAIL))?;
        let (config, config_path, warning) = load_config(&root);
        if let Some(warning) = warning {
            diag.log("warn", &warning);
        }

        let gpu = GpuContext::new_with_mode(hwnd, width, height, options.software)?;
        let glass = GlassPipeline::new(&gpu.device, width, height)?;
        let capture = DesktopCapture::new(&gpu.device, &gpu.context);
        let text = TextRenderer::new(&gpu.device)?;
        let back_buffer = gpu.back_buffer()?;
        let mut rtv = None;
        unsafe {
            gpu.device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))?
        };
        let rtv = rtv.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let fallback_backdrop = selftest::fallback_backdrop(&gpu.device)?;

        let mut entries: Vec<Entry> = discover_installed()
            .into_iter()
            .take(MAX_CANDIDATES)
            .map(|app| Entry {
                title: app.name,
                subtitle: app.target.to_string_lossy().to_string(),
                target: app.target,
                args: app.args,
            })
            .collect();
        entries.sort_by_key(|entry| entry.title.to_lowercase());
        let candidates = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                Candidate::new(index.to_string(), entry.title.clone(), Kind::App)
                    .with_subtitle(entry.subtitle.clone())
            })
            .collect();

        let parsed_hotkey = hotkey::parse(&config.launcher.hotkey)
            .or_else(|error| {
                diag.log("warn", &error);
                hotkey::parse("Alt+Space")
            })
            .map_err(|_| windows::core::Error::from(E_FAIL))?;
        let material = material_for_id(&config.appearance.material);
        let selftest = options.selftest_frames.map(|target_frames| SelftestState {
            target_frames,
            frames: 0,
            report: options.report.clone(),
            finished: false,
        });

        let hardware = gpu.hardware;
        let mut launcher = Self {
            hwnd,
            gpu,
            glass,
            capture,
            text,
            rtv,
            fallback_backdrop,
            material,
            width,
            height,
            dpi,
            shown_at: Instant::now(),
            last_frame: Instant::now(),
            reveal: SpringState::at(0.0),
            reveal_spring: Spring::snappy(),
            reduced_motion: config.appearance.reduced_motion,
            luminance: 0.42,
            query: String::new(),
            entries,
            candidates,
            rows: Vec::new(),
            selected: 0,
            ranker: Ranker::new(now_secs()),
            hotkey: parsed_hotkey,
            hotkey_label: None,
            hotkey_fallback_used: false,
            tray: None,
            software: options.software,
            rebuilds: 0,
            config,
            config_path,
            diag,
            data_root: root,
            errors: Vec::new(),
            status: None,
            failure_reported: false,
            selftest,
        };
        launcher.refresh();
        launcher.diag.log(
            "info",
            &format!(
                "launcher created: {}x{} dpi {:.2} renderer={} capture={:?} mode={}",
                width,
                height,
                dpi,
                if hardware { "hardware" } else { "WARP" },
                launcher.capture.status,
                options.describe()
            ),
        );
        Ok(launcher)
    }

    /// Start frame pacing, register the global hotkey and add the tray icon.
    fn start(&mut self) {
        unsafe {
            SetTimer(self.hwnd, RENDER_TIMER, FRAME_INTERVAL_MS, None);
        }
        self.register_hotkey();
        // On a locked-down session the shell may refuse the icon; the launcher still
        // works, so this is logged rather than treated as fatal.
        self.tray = TrayIcon::install(self.hwnd, TRAY_CALLBACK, "AETHER — click to open");
        if self.tray.is_none() {
            self.diag.log("warn", "the shell refused the tray icon");
        }
        self.write_snapshot();
    }

    fn register_hotkey(&mut self) {
        // Try the configured binding, then the documented Ctrl+Alt+Space fallback so
        // a conflict with another shell does not leave the user without a hotkey.
        let fallback = hotkey::parse("Ctrl+Alt+Space").ok();
        let mut attempts: Vec<(Hotkey, bool)> = vec![(self.hotkey, false)];
        if let Some(fallback) = fallback {
            if fallback != self.hotkey {
                attempts.push((fallback, true));
            }
        }
        for (candidate, is_fallback) in attempts {
            let registered = unsafe {
                RegisterHotKey(
                    self.hwnd,
                    HOTKEY_TOGGLE,
                    modifiers_of(&candidate),
                    candidate.vk,
                )
            };
            if registered.is_ok() {
                self.hotkey_label = Some(candidate.label());
                self.hotkey_fallback_used = is_fallback;
                self.hotkey = candidate;
                if is_fallback {
                    self.diag.log(
                        "warn",
                        &format!("configured hotkey was refused; using {}", candidate.label()),
                    );
                }
                break;
            }
        }
        if self.hotkey_label.is_none() {
            self.diag
                .log("error", "no launcher hotkey could be registered");
            self.errors.push("hotkey".into());
        }
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    fn show(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.capture.resume();
        self.reveal = SpringState::at(0.0);
        self.query.clear();
        self.selected = 0;
        self.status = None;
        self.refresh();
        self.shown_at = Instant::now();
        self.last_frame = Instant::now();
    }

    fn hide(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        // Stop duplicating the desktop while nothing is visible: capture is the most
        // expensive part of an idle launcher.
        self.capture.pause();
    }

    fn toggle(&mut self) {
        if self.visible() {
            self.hide();
        } else {
            self.show();
        }
    }

    fn hide_after_launch(&mut self) {
        self.hide();
        self.query.clear();
        self.refresh();
    }

    fn resize(&mut self, width: u32, height: u32) -> WinResult<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.gpu.resize(width, height)?;
        self.glass.resize(&self.gpu.device, width, height)?;
        self.rebuild_rtv()?;
        self.width = width;
        self.height = height;
        self.update_capture_region();
        Ok(())
    }

    fn rebuild_rtv(&mut self) -> WinResult<()> {
        let back_buffer = self.gpu.back_buffer()?;
        let mut rtv = None;
        unsafe {
            self.gpu
                .device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))?
        }
        self.rtv = rtv.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        Ok(())
    }

    /// Tell the capture where the panel sits on the desktop so refraction samples the
    /// pixels actually behind it.
    fn update_capture_region(&mut self) {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rect) }.is_ok() {
            self.capture.set_region(
                rect.left,
                rect.top,
                (rect.right - rect.left).max(1) as u32,
                (rect.bottom - rect.top).max(1) as u32,
            );
        }
    }

    /// Recreate every device object after DXGI device loss.
    fn rebuild_graphics(&mut self, software: bool) -> WinResult<()> {
        let gpu = GpuContext::new_with_mode(self.hwnd, self.width, self.height, software)?;
        let glass = GlassPipeline::new(&gpu.device, self.width, self.height)?;
        let text = TextRenderer::new(&gpu.device)?;
        self.capture.rebind(&gpu.device, &gpu.context);
        self.fallback_backdrop = selftest::fallback_backdrop(&gpu.device)?;
        let back_buffer = gpu.back_buffer()?;
        let mut rtv = None;
        unsafe {
            gpu.device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))?
        };
        self.gpu = gpu;
        self.glass = glass;
        self.text = text;
        self.rtv = rtv.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        self.software = software;
        self.rebuilds += 1;
        self.update_capture_region();
        self.diag.log(
            "warn",
            &format!(
                "graphics rebuilt #{}{}",
                self.rebuilds,
                if software { " (software)" } else { "" }
            ),
        );
        self.write_snapshot();
        Ok(())
    }

    /// Re-rank entries for the current query, adding a path row when relevant.
    fn refresh(&mut self) {
        let trimmed = self.query.trim().to_string();
        let mut rows = Vec::with_capacity(VISIBLE_ROWS);
        if let Some(path) = typed_path(&trimmed) {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            rows.push(Row {
                title: format!("Open {name}"),
                subtitle: path.to_string_lossy().to_string(),
                action: Action::Path(path),
            });
        }
        let ranked = self.ranker.rank(&trimmed, &self.candidates);
        for scored in ranked {
            if rows.len() >= VISIBLE_ROWS {
                break;
            }
            if let Ok(index) = scored.candidate.id.parse::<usize>() {
                if let Some(entry) = self.entries.get(index) {
                    rows.push(Row {
                        title: entry.title.clone(),
                        subtitle: entry.subtitle.clone(),
                        action: Action::Entry(index),
                    });
                }
            }
        }
        self.rows = rows;
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
    }

    fn rescan(&mut self) {
        let mut entries: Vec<Entry> = discover_installed()
            .into_iter()
            .take(MAX_CANDIDATES)
            .map(|app| Entry {
                title: app.name,
                subtitle: app.target.to_string_lossy().to_string(),
                target: app.target,
                args: app.args,
            })
            .collect();
        entries.sort_by_key(|entry| entry.title.to_lowercase());
        self.candidates = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                Candidate::new(index.to_string(), entry.title.clone(), Kind::App)
                    .with_subtitle(entry.subtitle.clone())
            })
            .collect();
        self.entries = entries;
        self.refresh();
        self.set_status(format!("{} applications discovered", self.entries.len()));
        self.diag.log(
            "info",
            &format!("rescan found {} entries", self.entries.len()),
        );
    }

    fn set_status(&mut self, message: String) {
        self.status = Some((message, Instant::now()));
    }

    fn push_char(&mut self, ch: char) {
        if self.query.chars().count() >= 160 {
            return;
        }
        self.query.push(ch);
        self.selected = 0;
        self.refresh();
    }

    fn backspace(&mut self) {
        if self.query.pop().is_some() {
            self.selected = 0;
            self.refresh();
        }
    }

    fn move_selection(&mut self, delta: i32) {
        if self.rows.is_empty() {
            self.selected = 0;
            return;
        }
        let last = self.rows.len() - 1;
        let next = self.selected as i32 + delta;
        self.selected = next.clamp(0, last as i32) as usize;
    }

    fn select(&mut self, index: usize) {
        if index < self.rows.len() {
            self.selected = index;
        }
    }

    fn activate_selected(&mut self) {
        let Some(row) = self.rows.get(self.selected).cloned() else {
            return;
        };
        let outcome = match &row.action {
            Action::Entry(index) => match self.entries.get(*index) {
                Some(entry) => actions::open(self.hwnd, &entry.target, &entry.args),
                None => Err("that entry disappeared; rescan applications".to_string()),
            },
            Action::Path(path) => actions::open(self.hwnd, path, &[]),
        };
        match outcome {
            Ok(()) => {
                self.diag.log("info", &format!("opened {}", row.title));
                self.hide_after_launch();
            }
            Err(error) => {
                self.diag.log("error", &error);
                self.set_status(error);
            }
        }
    }

    fn cycle_preset(&mut self) {
        let current = self.material.preset;
        let index = Preset::ALL.iter().position(|p| *p == current).unwrap_or(0);
        let next = Preset::ALL[(index + 1) % Preset::ALL.len()];
        self.material = next.material();
        self.config.appearance.material = next.id().to_string();
        if let Err(error) = self.config.save(&self.config_path) {
            self.diag
                .log("warn", &format!("could not save the preset: {error}"));
        }
        let label = format!("Glass preset: {}", next.display_name());
        if let Some(tray) = &self.tray {
            tray.update_tip(&format!("AETHER — {} — click to open", next.display_name()));
        }
        self.set_status(label);
        self.diag
            .log("info", &format!("preset set to {}", next.id()));
    }

    fn preset_label(&self) -> String {
        format!("Glass: {}", self.material.preset.display_name())
    }

    fn write_snapshot(&self) {
        let fields = vec![
            (
                "renderer",
                if self.gpu.hardware {
                    "hardware D3D11"
                } else {
                    "WARP software"
                }
                .to_string(),
            ),
            ("adapter", self.gpu.adapter_name.clone()),
            ("device_rebuilds", self.rebuilds.to_string()),
            ("capture", format!("{:?}", self.capture.status)),
            ("capture_frames", self.capture.frames.to_string()),
            (
                "hotkey",
                self.hotkey_label.clone().unwrap_or_else(|| "none".into()),
            ),
            ("hotkey_fallback", self.hotkey_fallback_used.to_string()),
            ("tray", self.tray.is_some().to_string()),
            ("preset", self.material.preset.id().to_string()),
            ("applications", self.entries.len().to_string()),
            (
                "panel",
                format!("{}x{} @ {:.2}x", self.width, self.height, self.dpi),
            ),
            (
                "self_capture_excluded",
                self.errors
                    .iter()
                    .all(|e| e != "display-affinity")
                    .to_string(),
            ),
            ("data_root", self.data_root.to_string_lossy().to_string()),
        ];
        if let Err(error) = self.diag.snapshot(&fields) {
            self.diag
                .log("warn", &format!("diagnostics snapshot failed: {error}"));
        }
    }

    fn render(&mut self) -> WinResult<()> {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        let time = self.shown_at.elapsed().as_secs_f32();

        // Spring-driven appear animation; reduced motion snaps instantly.
        self.reveal
            .step(self.reveal_spring, 1.0, dt.min(0.05), self.reduced_motion);

        // Capture is GPU-only: the newest desktop frame is copied into a private
        // texture the glass shader samples. Nothing is read back to the CPU.
        if self.capture.is_active() {
            self.capture.capture_frame();
            if self.capture.lost {
                self.diag
                    .log("warn", "desktop duplication was lost; recreating");
                self.capture.reset();
            }
        }
        let backdrop = self
            .capture
            .texture()
            .cloned()
            .unwrap_or_else(|| self.fallback_backdrop.clone());
        // DirectComposition is live (the window exists), so only capture decides
        // between real refraction and the acrylic fallback.
        let mode = GlassMode::choose(self.capture.is_active(), true, false, &self.material);
        let (offset, scale) = self.capture.uv_region();
        let uniforms = GlassUniforms::from_material(
            &self.material,
            [self.width, self.height],
            self.dpi,
            time,
            self.luminance,
        )
        .with_backdrop_region(offset, scale)
        .with_reveal(self.reveal.value)
        // Fewer blur taps on a software device: the pass count is identical, only the
        // per-pass fetch count changes, so the look stays the same and the cost does not.
        .with_quality(aether_glass::optics::Quality::for_hardware(
            self.gpu.hardware,
            !self.gpu.hardware, // hardware == false is the WARP rasteriser
        ))
        .with_mode(mode)
        // Repair any non-finite value before it reaches the constant buffer: one NaN
        // turns the whole pane black with no diagnostic.
        .sanitize();
        self.glass
            .render(&self.gpu.context, &backdrop, &self.rtv, &uniforms)?;

        let back_buffer = self.gpu.back_buffer()?;
        let width_dip = self.width as f32 / self.dpi;
        let height_dip = self.height as f32 / self.dpi;
        let placeholder = self.query.trim().is_empty();
        let query = if placeholder {
            "Search applications, or type a path".to_string()
        } else {
            self.query.clone()
        };
        let footer = match &self.hotkey_label {
            Some(key) => format!(
                "Enter opens · ↑↓ select · Ctrl+P preset · Ctrl+R rescan · {key} toggles · Ctrl+Q quits"
            ),
            None => {
                "Enter opens · ↑↓ select · Ctrl+P preset · no hotkey registered · Ctrl+Q quits"
                    .to_string()
            }
        };
        let caret_on = (time * 2.0) as u32 % 2 == 0;
        let rows = self.rows.clone();
        let selected = self.selected;
        let status = self
            .status
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs_f32() < STATUS_HOLD_SECS)
            .map(|(message, _)| message.clone());
        let preset_label = self.preset_label();

        let text = &self.text;
        text.frame(&back_buffer, self.dpi, width_dip, height_dip, |canvas| {
            canvas.text(
                &query,
                TextStyle::Display,
                if placeholder {
                    Tone::Tertiary
                } else {
                    Tone::Primary
                },
                24.0,
                22.0,
                (width_dip - 200.0, 40.0),
            )?;
            if !placeholder && caret_on {
                let (advance, _) = canvas.measure(&query, TextStyle::Display)?;
                canvas.fill_rect(
                    Tone::Accent,
                    (24.0 + advance + 1.0).min(width_dip - 30.0),
                    26.0,
                    2.0,
                    26.0,
                )?;
            }

            let (preset_width, _) = canvas.measure(&preset_label, TextStyle::Caption)?;
            canvas.text(
                &preset_label,
                TextStyle::Caption,
                Tone::Tertiary,
                (width_dip - 24.0 - preset_width).max(24.0),
                32.0,
                (preset_width + 2.0, 16.0),
            )?;
            canvas.fill_rect(Tone::Hairline, 20.0, 80.0, width_dip - 40.0, 1.0)?;

            if rows.is_empty() {
                canvas.text(
                    if placeholder {
                        "No applications were discovered for this account"
                    } else {
                        "Nothing matches — press Ctrl+R to rescan"
                    },
                    TextStyle::Body,
                    Tone::Secondary,
                    28.0,
                    ROW_TOP + 4.0,
                    (width_dip - 56.0, 24.0),
                )?;
            }

            for (index, row) in rows.iter().enumerate() {
                let y = ROW_TOP + index as f32 * ROW_HEIGHT;
                if index == selected {
                    canvas.fill_rect(Tone::Selection, 16.0, y - 8.0, width_dip - 32.0, 50.0)?;
                }
                canvas.text(
                    &row.title,
                    TextStyle::Title,
                    Tone::Primary,
                    28.0,
                    y,
                    (width_dip - 64.0, 22.0),
                )?;
                if !row.subtitle.is_empty() {
                    canvas.text(
                        &row.subtitle,
                        TextStyle::Caption,
                        Tone::Secondary,
                        28.0,
                        y + 20.0,
                        (width_dip - 64.0, 16.0),
                    )?;
                }
            }

            if let Some(status) = &status {
                canvas.text(
                    status,
                    TextStyle::Body,
                    Tone::Accent,
                    24.0,
                    height_dip - 58.0,
                    (width_dip - 48.0, 20.0),
                )?;
            }
            canvas.text(
                &footer,
                TextStyle::Caption,
                Tone::Tertiary,
                24.0,
                height_dip - 30.0,
                (width_dip - 48.0, 16.0),
            )?;
            Ok(())
        })?;

        self.gpu.present()?;
        if let Some(state) = &mut self.selftest {
            state.frames += 1;
        }
        Ok(())
    }

    fn row_at(&self, x_dip: f32, y_dip: f32) -> Option<usize> {
        if x_dip < 16.0 || x_dip > self.width as f32 / self.dpi - 16.0 {
            return None;
        }
        for index in 0..self.rows.len() {
            let top = ROW_TOP + index as f32 * ROW_HEIGHT - 8.0;
            if y_dip >= top && y_dip <= top + 50.0 {
                return Some(index);
            }
        }
        None
    }

    fn finish_selftest(&mut self) -> bool {
        let Some(state) = &self.selftest else {
            return false;
        };
        if state.finished || state.frames < state.target_frames {
            return false;
        }
        let report = WindowReport {
            frames: state.frames,
            hardware: self.gpu.hardware,
            adapter: self.gpu.adapter_name.clone(),
            capture: format!("{:?}", self.capture.status),
            hotkey: self.hotkey_label.clone().unwrap_or_else(|| "none".into()),
            tray: self.tray.is_some(),
            width: self.width,
            height: self.height,
            dpi: self.dpi,
            errors: self.errors.clone(),
            window_error: None,
        };
        let pipeline = selftest::pipeline_check();
        let path = selftest::report_path(state.report.as_deref());
        let json = report.to_json(&pipeline);
        if let Err(error) = selftest::write_report(&path, &json) {
            self.diag.log(
                "error",
                &format!("could not write the self-test report: {error}"),
            );
            return true;
        }
        self.diag.log("info", &format!("self-test report: {json}"));
        if let Some(state) = &mut self.selftest {
            state.finished = true;
        }
        true
    }

    fn fail(&mut self, stage: &str, message: &str) {
        if self.failure_reported {
            return;
        }
        self.failure_reported = true;
        self.diag.log("error", &format!("{stage}: {message}"));
        self.errors.push(stage.to_string());
        // A self-test must never block on a modal dialog.
        if self.selftest.is_some() {
            let report = WindowReport {
                frames: self.selftest.as_ref().map(|s| s.frames).unwrap_or(0),
                hardware: self.gpu.hardware,
                adapter: self.gpu.adapter_name.clone(),
                capture: format!("{:?}", self.capture.status),
                hotkey: self.hotkey_label.clone().unwrap_or_else(|| "none".into()),
                tray: self.tray.is_some(),
                width: self.width,
                height: self.height,
                dpi: self.dpi,
                errors: self.errors.clone(),
                window_error: Some(format!("{stage}: {message}")),
            };
            let path =
                selftest::report_path(self.selftest.as_ref().and_then(|s| s.report.as_deref()));
            let _ = selftest::write_report(
                &path,
                &report.to_json(&selftest::PipelineReport {
                    ok: false,
                    detail: "the window failed before the pipeline check ran".into(),
                    covered_pixels: 0,
                    total_pixels: 0,
                }),
            );
            unsafe { PostQuitMessage(1) };
            return;
        }
        let body = wide(&format!(
            "AETHER stopped rendering the launcher.\n\n{stage}: {message}\n\nDiagnostics: {}\nLog: {}",
            self.diag.snapshot_path().display(),
            self.diag.log_path().display()
        ));
        unsafe {
            MessageBoxW(
                self.hwnd,
                PCWSTR(body.as_ptr()),
                windows::core::w!("AETHER OS"),
                MB_ICONERROR | MB_OK,
            );
            PostQuitMessage(1);
        }
    }
}

thread_local! {
    static OPTIONS: RefCell<LaunchOptions> = RefCell::new(LaunchOptions::default());
    static LAUNCHER: RefCell<Option<Launcher>> = const { RefCell::new(None) };
}

fn with_launcher<R>(f: impl FnOnce(&mut Launcher) -> R) -> Option<R> {
    LAUNCHER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => slot.as_mut().map(f),
        Err(_) => None, // re-entrant call from the tray menu's nested message loop
    })
}

fn selftest_pending() -> bool {
    OPTIONS.with(|cell| cell.borrow().selftest_frames.is_some())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CREATE => match Launcher::new(hwnd) {
            Ok(launcher) => {
                LAUNCHER.with(|cell| *cell.borrow_mut() = Some(launcher));
                with_launcher(|launcher| launcher.start());
                LRESULT(0)
            }
            Err(error) => {
                if selftest_pending() {
                    let report = WindowReport {
                        frames: 0,
                        hardware: false,
                        adapter: "none".into(),
                        capture: "unavailable".into(),
                        hotkey: "none".into(),
                        tray: false,
                        width: 0,
                        height: 0,
                        dpi: 1.0,
                        errors: vec!["window-create".into()],
                        window_error: Some(error.to_string()),
                    };
                    let path =
                        OPTIONS.with(|cell| selftest::report_path(cell.borrow().report.as_deref()));
                    let _ = selftest::write_report(
                        &path,
                        &report.to_json(&selftest::PipelineReport {
                            ok: false,
                            detail: "the launcher window could not be created".into(),
                            covered_pixels: 0,
                            total_pixels: 0,
                        }),
                    );
                    PostQuitMessage(1);
                    return LRESULT(0);
                }
                let body = wide(&format!(
                    "AETHER could not create the glass surface.\n\n{error}\n\nThis usually means DirectComposition and Direct3D 11 are unavailable (remote session, VM without a display, or a driver refusal). Try the software renderer:\n\n    AETHER.exe --software"
                ));
                unsafe {
                    MessageBoxW(
                        hwnd,
                        PCWSTR(body.as_ptr()),
                        windows::core::w!("AETHER OS"),
                        MB_ICONERROR | MB_OK,
                    );
                }
                LRESULT(-1)
            }
        },
        WM_SIZE => {
            let width = (lparam.0 & 0xFFFF) as u32;
            let height = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if let Some(Err(error)) = with_launcher(|launcher| launcher.resize(width, height)) {
                with_launcher(|launcher| launcher.fail("resize", &error.to_string()));
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == RENDER_TIMER {
                let outcome = with_launcher(|launcher| {
                    if !launcher.visible() {
                        return None;
                    }
                    match launcher.render() {
                        Ok(()) => {
                            if launcher.finish_selftest() {
                                unsafe { PostQuitMessage(0) };
                            }
                            None
                        }
                        Err(error) => Some(error),
                    }
                });
                if let Some(Some(error)) = outcome {
                    let lost = device_lost(&error);
                    if lost {
                        // Device reset, GPU removal or driver update: rebuild. If the
                        // hardware device already failed twice, fall back to WARP.
                        let software =
                            with_launcher(|launcher| launcher.rebuilds >= 1).unwrap_or(true);
                        let rebuilt = with_launcher(|launcher| launcher.rebuild_graphics(software));
                        if !matches!(rebuilt, Some(Ok(()))) {
                            with_launcher(|launcher| {
                                launcher.fail("device loss", &error.to_string())
                            });
                        }
                    } else {
                        with_launcher(|launcher| launcher.fail("frame", &error.to_string()));
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            // The surface is composed by DirectComposition; validating is enough to
            // stop WM_PAINT from repeating, and the next timer tick redraws.
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_TOGGLE {
                with_launcher(|launcher| launcher.toggle());
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let key = wparam.0 as u16;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            match key {
                k if k == VK_ESCAPE.0 => {
                    with_launcher(|launcher| launcher.hide());
                }
                k if k == VK_UP.0 => {
                    with_launcher(|launcher| launcher.move_selection(-1));
                }
                k if k == VK_DOWN.0 => {
                    with_launcher(|launcher| launcher.move_selection(1));
                }
                k if k == VK_PRIOR.0 => {
                    with_launcher(|launcher| launcher.move_selection(-5));
                }
                k if k == VK_NEXT.0 => {
                    with_launcher(|launcher| launcher.move_selection(5));
                }
                k if k == VK_HOME.0 => {
                    with_launcher(|launcher| launcher.select(0));
                }
                k if k == VK_END.0 => {
                    with_launcher(|launcher| {
                        let last = launcher.rows.len().saturating_sub(1);
                        launcher.select(last);
                    });
                }
                k if k == VK_RETURN.0 => {
                    with_launcher(|launcher| launcher.activate_selected());
                }
                k if k == VK_BACK.0 => {
                    with_launcher(|launcher| launcher.backspace());
                }
                k if k == VK_Q.0 && ctrl => {
                    with_launcher(|launcher| launcher.hide());
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    };
                }
                k if k == VK_P.0 && ctrl => {
                    with_launcher(|launcher| launcher.cycle_preset());
                }
                k if k == VK_R.0 && ctrl => {
                    with_launcher(|launcher| launcher.rescan());
                }
                k if k == VK_SPACE.0 && alt => {
                    // Alt+Space arrives here when the global registration failed.
                    with_launcher(|launcher| launcher.toggle());
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let value = wparam.0 as u32;
            if let Some(ch) = char::from_u32(value) {
                if !ch.is_control() {
                    with_launcher(|launcher| launcher.push_char(ch));
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            with_launcher(|launcher| {
                let dpi = launcher.dpi;
                if let Some(index) = launcher.row_at(x / dpi, y / dpi) {
                    launcher.select(index);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            with_launcher(|launcher| {
                let dpi = launcher.dpi;
                if let Some(index) = launcher.row_at(x / dpi, y / dpi) {
                    launcher.select(index);
                    launcher.activate_selected();
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let step = if delta >= 0 { -1 } else { 1 };
            with_launcher(|launcher| launcher.move_selection(step));
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // lparam is the suggested window rect for the new DPI.
            let suggested = lparam.0 as *const RECT;
            if !suggested.is_null() {
                let rect = *suggested;
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None::<&HWND>,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            with_launcher(|launcher| {
                let raw = unsafe { GetDpiForWindow(hwnd) };
                if raw != 0 {
                    launcher.dpi = raw as f32 / 96.0;
                }
                let width = launcher.width;
                let height = launcher.height;
                if let Err(error) = launcher.resize(width, height) {
                    launcher.diag.log("warn", &format!("DPI resize: {error}"));
                }
                launcher
                    .diag
                    .log("info", &format!("DPI changed to {:.2}", launcher.dpi));
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            with_launcher(|launcher| {
                // Monitor layout changed: the captured desktop size is stale and the
                // duplication object is invalid.
                launcher.capture.reset();
                let width = launcher.width;
                let height = launcher.height;
                if let Err(error) = launcher.resize(width, height) {
                    launcher
                        .diag
                        .log("warn", &format!("display change resize: {error}"));
                }
                launcher.update_capture_region();
                launcher.diag.log("info", "display configuration changed");
            });
            LRESULT(0)
        }
        m if m == TRAY_CALLBACK => {
            let mouse = (lparam.0 & 0xFFFF) as u32;
            if mouse == WM_LBUTTONDOWN {
                with_launcher(|launcher| launcher.toggle());
            } else if mouse == WM_RBUTTONUP {
                // Show the menu, then act on it outside the borrow.
                let label = with_launcher(|launcher| launcher.preset_label()).unwrap_or_default();
                if let Some(choice) = tray::show_menu(hwnd, &label) {
                    with_launcher(|launcher| match choice {
                        tray::command::SHOW => launcher.show(),
                        tray::command::NEXT_PRESET => launcher.cycle_preset(),
                        tray::command::RELOAD_APPS => launcher.rescan(),
                        tray::command::OPEN_DIAGNOSTICS => {
                            let path = launcher.diag.snapshot_path().to_path_buf();
                            let _ = actions::open(hwnd, &path, &[]);
                        }
                        tray::command::OPEN_LOGS => {
                            let path = aether_core::paths::logs_dir(&launcher.data_root);
                            let _ = actions::open(hwnd, &path, &[]);
                        }
                        tray::command::QUIT => {
                            launcher.hide();
                            unsafe {
                                let _ = DestroyWindow(hwnd);
                            };
                        }
                        _ => {}
                    });
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            with_launcher(|launcher| unsafe {
                let _ = UnregisterHotKey(launcher.hwnd, HOTKEY_TOGGLE);
                let _ = KillTimer(launcher.hwnd, RENDER_TIMER);
                launcher.tray = None;
                launcher.diag.log("info", "launcher closed");
            });
            LAUNCHER.with(|cell| *cell.borrow_mut() = None);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Create the launcher window and run its message loop.
///
/// Blocks until the window is destroyed; returns the process exit code.
pub fn run_launcher() -> Result<i32, String> {
    run_launcher_with(LaunchOptions::default())
}

/// Create the launcher window and run its message loop with explicit options.
pub fn run_launcher_with(options: LaunchOptions) -> Result<i32, String> {
    unsafe {
        let module = GetModuleHandleW(PCWSTR::null()).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let class_name = windows::core::w!("AetherLauncherWindow");
        OPTIONS.with(|cell| *cell.borrow_mut() = options.clone());

        let dpi = {
            let raw = GetDpiForSystem();
            if raw == 0 {
                1.0
            } else {
                raw as f32 / 96.0
            }
        };
        let width = (PANEL_WIDTH_DIP * dpi).round() as i32;
        let height = (PANEL_HEIGHT_DIP * dpi).round() as i32;
        let work = ShellState::new().work_area().unwrap_or(RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        });
        let x = work.left + ((work.right - work.left) - width) / 2;
        // Sit slightly above centre, like a launcher palette rather than a dialog.
        let y = work.top + ((work.bottom - work.top) - height) * 38 / 100;

        let cursor = LoadCursorW(None::<&HINSTANCE>, IDC_ARROW).unwrap_or_default();
        let window_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: cursor,
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassExW(&window_class) == 0 {
            return Err("RegisterClassExW failed".into());
        }

        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            windows::core::w!("AETHER"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None::<&HWND>,
            None::<&windows::Win32::UI::WindowsAndMessaging::HMENU>,
            instance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        // Never let the panel appear in its own backdrop, or every frame would show
        // the previous one recursively. WDA_EXCLUDEFROMCAPTURE needs Windows 10 2004+;
        // older builds simply keep a static backdrop.
        let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok();
        with_launcher(|launcher| {
            if !excluded {
                launcher.errors.push("display-affinity".into());
                launcher.diag.log(
                    "warn",
                    "self-capture exclusion is unavailable on this build",
                );
            }
        });

        if options.startup_hidden {
            // Start in the tray without duplicating the desktop until it is needed.
            with_launcher(|launcher| launcher.capture.pause());
        } else {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
        }
        with_launcher(|launcher| launcher.update_capture_region());

        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, None::<&HWND>, 0, 0);
            // GetMessage returns -1 on error and 0 for WM_QUIT; neither means
            // "keep running".
            if result.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        Ok(message.wParam.0 as i32)
    }
}
