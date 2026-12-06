//! The launcher window: a real Win32 popup that hosts the DirectComposition glass
//! surface, a DirectWrite text pass and a real `GetMessage` loop.
//!
//! This is the minimal runnable shell. It is deliberately one window and one panel:
//! discovery runs once at startup, typing filters the ranked list, and the panel is
//! drawn every 16 ms with the same `GlassPipeline` the rest of the suite uses.
//! Clicking a result does not launch anything yet — see `docs/CAPABILITY_MATRIX.md`.

use std::cell::RefCell;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use aether_glass::material::GlassMaterial;
use aether_glass::material_for_id;
use aether_glass::optics::GlassUniforms;
use aether_search::{Candidate, Kind, Ranker};

use windows::core::{Result as WinResult, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11RenderTargetView, ID3D11ShaderResourceView, D3D11_BIND_SHADER_RESOURCE,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_BACK,
    VK_CONTROL, VK_ESCAPE, VK_Q, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, IsWindowVisible,
    LoadCursorW, MessageBoxW, PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetTimer,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, IDC_ARROW, MB_ICONERROR, MB_OK, MSG,
    SW_HIDE, SW_SHOWNORMAL, WM_CHAR, WM_CREATE, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_PAINT,
    WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::win::backdrop::DesktopCapture;
use crate::win::device::GpuContext;
use crate::win::discovery::discover_installed;
use crate::win::glass::GlassPipeline;
use crate::win::shell::ShellState;
use crate::win::text::{TextRenderer, TextStyle, Tone};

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

#[derive(Clone, Debug)]
struct Row {
    title: String,
    subtitle: String,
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
    luminance: f32,
    query: String,
    candidates: Vec<Candidate>,
    rows: Vec<Row>,
    ranker: Ranker,
    hotkey_label: Option<String>,
    failure_reported: bool,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A 1x1 black texture used as the backdrop when Desktop Duplication is unavailable,
/// so the glass pipeline always has a source texture to sample.
fn fallback_backdrop(device: &ID3D11Device) -> WinResult<ID3D11ShaderResourceView> {
    let pixels = [0u8, 0, 0, 0];
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 1,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr() as *const core::ffi::c_void,
        SysMemPitch: 4,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, Some(&init), Some(&mut texture))? };
    let texture = texture.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    let mut srv = None;
    unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut srv))? };
    srv.ok_or_else(|| windows::core::Error::from(E_FAIL))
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

        let gpu = GpuContext::new(hwnd, width, height)?;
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
        let fallback_backdrop = fallback_backdrop(&gpu.device)?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut candidates: Vec<Candidate> = discover_installed()
            .into_iter()
            .take(MAX_CANDIDATES)
            .map(|app| {
                Candidate::new(app.name.to_lowercase(), app.name, Kind::App)
                    .with_subtitle(app.target.to_string_lossy().to_string())
            })
            .collect();
        candidates.sort_by(|a, b| a.title.cmp(&b.title));

        let mut launcher = Self {
            hwnd,
            gpu,
            glass,
            capture,
            text,
            rtv,
            fallback_backdrop,
            material: material_for_id("liquid-glass"),
            width,
            height,
            dpi,
            shown_at: Instant::now(),
            luminance: 0.42,
            query: String::new(),
            candidates,
            rows: Vec::new(),
            ranker: Ranker::new(now),
            hotkey_label: None,
            failure_reported: false,
        };
        launcher.refresh();
        Ok(launcher)
    }

    /// Start frame pacing and register the global launcher hotkey.
    fn start(&mut self) {
        unsafe {
            SetTimer(self.hwnd, RENDER_TIMER, FRAME_INTERVAL_MS, None);
            // Alt+Space is the documented binding. It can be taken by another shell,
            // so fall back to Ctrl+Alt+Space and report which one actually registered
            // in the footer instead of silently doing nothing.
            let modifiers = [MOD_ALT, MOD_CONTROL | MOD_ALT];
            let labels = ["Alt+Space", "Ctrl+Alt+Space"];
            for (mods, label) in modifiers.iter().zip(labels) {
                if RegisterHotKey(
                    self.hwnd,
                    HOTKEY_TOGGLE,
                    *mods | MOD_NOREPEAT,
                    u32::from(VK_SPACE.0),
                )
                .is_ok()
                {
                    self.hotkey_label = Some(label.to_string());
                    break;
                }
            }
        }
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    fn toggle(&mut self) {
        unsafe {
            if self.visible() {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            } else {
                let _ = ShowWindow(self.hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        self.shown_at = Instant::now();
    }

    fn resize(&mut self, width: u32, height: u32) -> WinResult<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.gpu.resize(width, height)?;
        self.glass.resize(&self.gpu.device, width, height)?;
        let back_buffer = self.gpu.back_buffer()?;
        let mut rtv = None;
        unsafe {
            self.gpu
                .device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))?
        };
        self.rtv = rtv.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Re-rank the discovered applications for the current query.
    fn refresh(&mut self) {
        let ranked = self.ranker.rank(&self.query, &self.candidates);
        self.rows = ranked
            .into_iter()
            .take(VISIBLE_ROWS)
            .map(|scored| Row {
                title: scored.candidate.title,
                subtitle: scored.candidate.subtitle.unwrap_or_default(),
            })
            .collect();
    }

    fn push_char(&mut self, ch: char) {
        if self.query.chars().count() >= 120 {
            return;
        }
        self.query.push(ch);
        self.refresh();
    }

    fn backspace(&mut self) {
        if self.query.pop().is_some() {
            self.refresh();
        }
    }

    fn render(&mut self) -> WinResult<()> {
        let time = self.shown_at.elapsed().as_secs_f32();
        // Capture is GPU-only: this copies the newest desktop frame into a private
        // texture that the glass shader samples. Nothing is read back to the CPU.
        self.capture.capture_frame();
        let backdrop = self
            .capture
            .texture()
            .cloned()
            .unwrap_or_else(|| self.fallback_backdrop.clone());
        let uniforms = GlassUniforms::from_material(
            &self.material,
            [self.width, self.height],
            self.dpi,
            time,
            self.luminance,
        );
        self.glass.render(
            &self.gpu.context,
            &backdrop,
            &self.rtv,
            &uniforms,
            self.width,
            self.height,
        )?;

        let back_buffer = self.gpu.back_buffer()?;
        let width_dip = self.width as f32 / self.dpi;
        let height_dip = self.height as f32 / self.dpi;
        let placeholder = self.query.trim().is_empty();
        let query = if placeholder {
            "Search applications".to_string()
        } else {
            self.query.clone()
        };
        let footer = match &self.hotkey_label {
            Some(key) => format!(
                "Esc hides · {key} toggles · Ctrl+Q quits · Enter is not wired in this build"
            ),
            None => "Esc hides · no hotkey registered · Ctrl+Q quits".to_string(),
        };
        let caret_on = (time * 2.0) as u32 % 2 == 0;
        let rows = self.rows.clone();

        let text = &self.text;
        text.frame(&back_buffer, self.dpi, width_dip, height_dip, |canvas| {
            if placeholder {
                canvas.text(
                    &query,
                    TextStyle::Display,
                    Tone::Tertiary,
                    28.0,
                    22.0,
                    width_dip - 56.0,
                    40.0,
                )?;
            } else {
                canvas.text(
                    &query,
                    TextStyle::Display,
                    Tone::Primary,
                    28.0,
                    22.0,
                    width_dip - 56.0,
                    40.0,
                )?;
                if caret_on {
                    let (advance, _) = canvas.measure(&query, TextStyle::Display)?;
                    canvas.fill_rect(
                        Tone::Accent,
                        (28.0 + advance + 1.0).min(width_dip - 30.0),
                        26.0,
                        2.0,
                        26.0,
                    )?;
                }
            }

            canvas.fill_rect(Tone::Hairline, 24.0, 80.0, width_dip - 48.0, 1.0)?;

            if rows.is_empty() {
                canvas.text(
                    if placeholder {
                        "No applications were discovered for this account"
                    } else {
                        "No matching applications"
                    },
                    TextStyle::Body,
                    Tone::Secondary,
                    32.0,
                    100.0,
                    width_dip - 64.0,
                    24.0,
                )?;
            }

            let mut y = 96.0;
            for (index, row) in rows.iter().enumerate() {
                if index == 0 {
                    canvas.fill_rect(Tone::Selection, 20.0, y - 8.0, width_dip - 40.0, 50.0)?;
                }
                canvas.text(
                    &row.title,
                    TextStyle::Title,
                    Tone::Primary,
                    32.0,
                    y,
                    width_dip - 72.0,
                    22.0,
                )?;
                if !row.subtitle.is_empty() {
                    canvas.text(
                        &row.subtitle,
                        TextStyle::Caption,
                        Tone::Secondary,
                        32.0,
                        y + 20.0,
                        width_dip - 72.0,
                        16.0,
                    )?;
                }
                y += 52.0;
            }

            canvas.text(
                &footer,
                TextStyle::Caption,
                Tone::Tertiary,
                28.0,
                height_dip - 32.0,
                width_dip - 56.0,
                18.0,
            )?;
            Ok(())
        })?;

        self.gpu.present()
    }

    fn fail(&mut self, stage: &str, message: &str) {
        if self.failure_reported {
            return;
        }
        self.failure_reported = true;
        let body = wide(&format!(
            "AETHER stopped rendering the launcher.\n\n{stage}: {message}\n\nRun `aether doctor` for a capability report."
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
    static LAUNCHER: RefCell<Option<Launcher>> = const { RefCell::new(None) };
}

fn with_launcher<R>(f: impl FnOnce(&mut Launcher) -> R) -> Option<R> {
    LAUNCHER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => slot.as_mut().map(f),
        Err(_) => None,
    })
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
                let body = wide(&format!(
                    "AETHER could not create the glass surface.\n\n{error}\n\nThis usually means DirectComposition or hardware Direct3D 11 is unavailable (remote session, VM without GPU, or a driver refusal)."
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
                    if launcher.visible() {
                        launcher.render().err()
                    } else {
                        None
                    }
                });
                if let Some(Some(error)) = outcome {
                    with_launcher(|launcher| launcher.fail("frame", &error.to_string()));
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
            if key == VK_ESCAPE.0 {
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else if key == VK_BACK.0 {
                with_launcher(|launcher| launcher.backspace());
            } else if key == VK_Q.0 && ctrl {
                let _ = ShowWindow(hwnd, SW_HIDE);
                PostQuitMessage(0);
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
        WM_DESTROY => {
            with_launcher(|launcher| unsafe {
                let _ = UnregisterHotKey(launcher.hwnd, HOTKEY_TOGGLE);
                let _ =
                    windows::Win32::UI::WindowsAndMessaging::KillTimer(launcher.hwnd, RENDER_TIMER);
            });
            LAUNCHER.with(|cell| *cell.borrow_mut() = None);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Create the launcher window and run its message loop. Returns the process exit code.
///
/// `aether run` calls this on Windows. It blocks until the window is destroyed.
pub fn run_launcher() -> Result<i32, String> {
    unsafe {
        let module = GetModuleHandleW(PCWSTR::null()).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let class_name = windows::core::w!("AetherLauncherWindow");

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

        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);

        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, None::<&HWND>, 0, 0);
            // GetMessage returns -1 on error and 0 for WM_QUIT; neither should be
            // treated as "keep running".
            if result.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        Ok(message.wParam.0 as i32)
    }
}
