# Capability matrix

Legend:

- **Tested** — implemented and covered by unit tests that ran on the development host (Linux).
- **Type-checked** — Windows-only code that compiles for `x86_64-pc-windows-msvc` but was
  never executed: no Windows machine was available.
- **Not implemented** — no code, or a stub that reports the gap.
- **Blocked** — needs hardware or a signing identity this environment does not have.

| Area | Delivered | Status |
|---|---|---|
| Config: versioned JSON, migration, atomic save | `aether-core::config` | Tested (29 tests in crate) |
| Design tokens, 12 glass quality tiers | `aether-core::tokens`, `aether-glass::material` | Tested |
| Glass optical model: Fresnel, refraction, dispersion, adaptive tint, sanitizer, fallback choice | `aether-glass::optics` | Tested |
| HLSL: `VS_Fullscreen`, `PS_Downsample`, `PS_Blur`, `PS_Displacement`, `PS_Composite`, `PS_Shadow` | `aether-glass/shaders/*.hlsl` | Sources present, entry points validated at test time; **never compiled by a GPU** |
| D3D11 device + DXGI composition swap chain + DirectComposition visual tree | `aether-platform::win::device` | Type-checked |
| Runtime shader compilation and 5-pass glass pipeline | `aether-platform::win::glass` | Type-checked |
| Desktop capture (DXGI Desktop Duplication, GPU-only, no readback) | `aether-platform::win::backdrop` | Type-checked |
| Text rendering (Direct2D + DirectWrite over the glass back buffer, greyscale antialiasing) | `aether-platform::win::text` | Type-checked; single-line runs only (no wrapping, no glyph atlas, no rich text) |
| Window creation, message loop, timer pacing, hotkey, keyboard input | `aether-platform::win::window` | Type-checked; **never executed** |
| Launcher: ranking engine, sigils, calculator, units/currency | `aether-search` | Tested (42 tests) |
| Launcher panel (glass surface, query field, ranked results, `aether run`) | `aether-platform::win::window`, `aether-app::run_shell` | Type-checked; **never executed**. Enter/click does not launch a result yet |
| File index: SQLite schema, incremental walker, prune, ranked search | `aether-indexer` | Tested (12 tests) |
| File operations: copy/move/delete, cancel, conflict policy, batch rename rollback, recycler, SHA-256, dir sync plan | `aether-files` | Tested (37 tests) |
| File manager window, Quick Look, drop zone, disk analyzer | — | **Not implemented** (engine only) |
| App catalog: trust merge, AUMID ids, Settings URIs, MSVCRT quoting | `aether-apps` | Tested (13 tests) |
| App discovery: Start Menu `.lnk`, uninstall registry | `aether-platform::win::discovery` | Type-checked |
| Store (MSIX) package discovery | — | **Not implemented** (reported unsupported) |
| Dock layout, magnification, hide rules, grouping | `aether-ui::dock` | Tested (28 tests in crate) |
| Dock window + AppBar reservation + watchdog restore | `win::shell`, `win::watchdog` | Type-checked |
| Dynamic notch state machine, priority, morph, hit test | `aether-ui::notch` | Tested |
| Notch window rendering | — | **Not implemented** |
| 72 widgets (8 categories × 9) + capability-gated scheduler + backoff | `aether-widgets` | Tested (16 tests) |
| Widget rendering and data providers beyond CPU/memory/battery | — | **Not implemented** |
| Task manager: process sampling | `win::processes` (CPU, memory, process list, battery) | Type-checked |
| Task manager GPU/disk/network columns | — | **Not implemented**, capability report says why |
| Window manager (snap layouts, WinEvent tracking) | — | **Not implemented** |
| Profiles (6) + auto rules + monitor layout | `aether-ui::profiles` | Tested |
| Quick control center | — | **Not implemented** |
| Automation: rules, thresholds, cooldowns, rate limit, emergency stop | `aether-automation` | Tested (11 tests) |
| Automation execution of real actions | — | **Not implemented** (engine plans actions only) |
| Extension manifests, permission gate, JSON-lines host with timeout/desync kill | `aether-extensions` | Tested (17 tests) |
| Extension marketplace client | — | **Not implemented** |
| Vault (AES-256-GCM + Argon2id), archive guards, secret store | `aether-security` | Tested (13 tests) |
| Clipboard history / secret detection | classification only | Partial |
| Installer (`AETHER-Setup.exe`) | `scripts/installer.iss` (Inno Setup) | Script written, **never built** |
| Code signing | — | **Blocked** (no certificate) |
| CI for Windows build | `.github/workflows/windows.yml` | Written, **never run** |
| SBOM + checksums | `scripts/release.ps1` | Script written, **never run** |

## Performance targets

The targets (≤120 MB active, <100 ms warm launcher) are **not measured**: they need the
Windows binary and a Windows machine. The design decisions that protect them are in
place (lazy crates, size-tuned release profile, capability-gated polling, no web
engine, single process), but design is not a measurement.
