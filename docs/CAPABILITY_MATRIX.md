# Capability matrix

Legend:

- **Tested** — implemented and covered by unit tests that ran on the development host (Linux)
  and/or by the Windows CI job.
- **CI-compiled** — Windows-only code that the Windows CI job compiles, links and
  unit-tests on `windows-latest` (green run recorded in `docs/TEST_RESULTS.md`), but does
  not exercise interactively.
- **CI-executed** — code the CI job actually runs at runtime. Today this is limited to the
  console path: `aether-cli selftest` and `doctor`. The window/frame/installer test exists in
  `ci/windows.yml` but needs a token with the `workflow` scope before GitHub will accept
  the workflow file.
- **Type-checked** — Windows-only code that compiles for `x86_64-pc-windows-msvc` but has
  not been executed by a test.
- **Not implemented** — no code, or a stub that reports the gap.
- **Blocked** — needs hardware or a signing identity this environment does not have.

| Area | Delivered | Status |
|---|---|---|
| Config: versioned JSON, migration, atomic save | `aether-core::config` | Tested (29 tests in crate) |
| Design tokens, 12 glass quality tiers | `aether-core::tokens`, `aether-glass::material` | Tested |
| Glass optical model: Fresnel, refraction, dispersion, adaptive tint, sanitizer, fallback choice | `aether-glass::optics` | Tested |
| HLSL: `VS_Fullscreen`, `PS_Downsample`, `PS_Blur`, `PS_Displacement`, `PS_Composite`, `PS_Shadow` | `aether-glass/shaders/*.hlsl` | Entry points and constant-buffer layout tested; **never compiled by D3DCompile here** |
| D3D11 device (hardware → 11_0/10_1 → WARP) + DXGI composition swap chain + DirectComposition | `aether-platform::win::device` | CI-compiled |
| Runtime shader compilation and the five-pass pipeline (downsample → blur H → blur V → displacement → composite) | `aether-platform::win::glass` | CI-compiled; offscreen pixel check implemented but not yet run |
| CPU-computed normalised gaussian blur kernel, quality tiers (7/11/15 taps), uniform sanitisation | `aether-glass::optics` | Unit tested (kernel sums to 1, tap caps, NaN repair) |
| Reusable host ports (files, vault, index, automation, extensions) and a bounded event log | `aether-services::ports` | Unit tested with substituted fakes |
| Desktop capture (DXGI Desktop Duplication, GPU-only, no readback), panel-region UV mapping, access-loss recovery, self-capture exclusion | `aether-platform::win::backdrop`, `SetWindowDisplayAffinity` | Type-checked; duplication is unavailable in a CI session, so the acrylic fallback is what runs |
| Text rendering (Direct2D + DirectWrite over the glass back buffer, greyscale antialiasing) | `aether-platform::win::text` | Type-checked; single-line runs only (no wrapping, no glyph atlas, no rich text) |
| Window creation, message loop, timer pacing, DPI and display-change handling, device-loss rebuild, spring reveal | `aether-platform::win::window` | CI-compiled; **never executed** |
| Hotkey: configurable chord, `Ctrl+Alt+Space` fallback, reported label | `win::window`, `hotkey` grammar | Grammar tested (host); registration type-checked |
| Keyboard and mouse selection, Enter/click launching, typed-path opening, rescan | `win::window`, `win::actions` | Type-checked (input cannot be synthesised in CI) |
| Tray icon, context menu, diagnostics/log folder, quit | `win::tray` | Type-checked |
| Persistent diagnostics (`aether.log`, `diagnostics.txt`), redacted | `aether-platform::diagnostics` | Tested (3 tests) |
| Launcher: ranking engine, sigils, calculator, units/currency | `aether-search` | Tested (42 tests) |
| Launcher panel (glass surface, query field, ranked rows, selection) | `aether-platform::win::window` | CI-compiled; **never executed** |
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
| Installer (`AETHER-Setup.exe`): per-user install, shortcuts, `--startup` autostart, `--cleanup` uninstall | `scripts/installer.iss` (Inno Setup) | Script + smoke test written; **never built or executed** (needs the CI workflow update) |
| Portable package | `.github/workflows/windows.yml` | Artifact produced by the current CI job (retention is the default 90 days until the new workflow lands) |
| Reusable host facade for files, vault, index, automation, extensions, widgets | `aether-services` | Tested (8 tests) |
| Code signing | — | **Blocked** (no certificate); artifacts are labelled unsigned |
| CI for Windows build, tests, selftest | `.github/workflows/windows.yml` | Green on `5a96714` |
| CI for installer, startup, first frame, uninstall | `ci/windows.yml` | Written; blocked on `workflow` token scope (`ci/README.md`) |
| SBOM + checksums | `scripts/release.ps1`, CI | CI writes `SHA256SUMS`; the SBOM script is local-only |

## Performance targets

The targets (≤120 MB active, <100 ms warm launcher) are **not measured**: they need the
Windows binary and a Windows machine. The design decisions that protect them are in
place (lazy crates, size-tuned release profile, capability-gated polling, no web
engine, single process), but design is not a measurement.
