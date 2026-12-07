# AETHER OS

A native Windows desktop enhancement suite written in Rust: a glass-effect launcher,
file manager, dock, dynamic notch, task manager, window manager, 72 widgets, an
extension SDK and an automation engine — one process, no Electron, no WebView, no
bundled browser, no telemetry.

> **Status: launchable and installable launcher.** `AETHER.exe` opens the glass
> launcher on a Windows desktop: type to filter discovered applications, select with
> the keyboard or mouse, press Enter to open the app, file or folder. It has a tray
> icon, a configurable global hotkey, persisted diagnostics, a five-pass D3D11 glass
> pipeline with desktop-duplication refraction, hardware→WARP fallback and device-loss
> recovery. Windows CI compiles the workspace with `-D warnings`, runs every test and
> the self-test, and uploads the release binary. The expanded pipeline that also builds
> `AETHER-Setup.exe`, installs it silently, renders frames and uninstalls is committed
> at `ci/windows.yml`; enabling it needs a token with the `workflow` scope (see
> [ci/README.md](ci/README.md)). What is still missing is listed in
> [docs/CAPABILITY_MATRIX.md](docs/CAPABILITY_MATRIX.md); what was actually executed is
> in [docs/TEST_RESULTS.md](docs/TEST_RESULTS.md).

## What runs today

```bash
cargo run -p aether-app --bin aether-cli -- selftest      # cross-crate checks, real temp files
cargo run -p aether-app --bin aether-cli -- doctor        # what this machine can do
cargo run -p aether-app --bin aether-cli -- capabilities  # telemetry capability matrix
cargo test --workspace                                # unit tests
```

On Windows:

```
AETHER.exe                                  open the launcher (double click)
AETHER.exe --startup                        start in the notification area
AETHER.exe --software                       force the WARP software renderer
AETHER.exe --selftest-window 30 --report r.json
                                            render 30 real frames, write a JSON report
AETHER.exe --cleanup                        restore the desktop (used by the uninstaller)
```

`aether run` refuses to start on a non-Windows host instead of faking a desktop.

## Layout

15 crates, two binaries: `AETHER.exe` (GUI subsystem, opens the launcher) and
`aether-cli.exe` (console). The console tool is deliberately not named `aether.exe`:
Windows file names are case-insensitive, so `aether.exe` and `AETHER.exe` would be the
same file and the two binaries could not coexist in one directory.

| Crate | Responsibility |
|---|---|
| `aether-core` | geometry, springs/frame clock, design tokens, versioned JSON config, redacting logger, paths |
| `aether-glass` | 12 glass presets, optical model (refraction, dispersion, Fresnel, adaptive tint), HLSL sources |
| `aether-search` | typo-tolerant matcher, frecency ranking, calculator, offline units/currency, sigil queries |
| `aether-indexer` | SQLite file index with incremental walker and ranked prefix search |
| `aether-files` | real copy/move/delete with cancellation, conflicts, two-phase rename, recycler, hashing |
| `aether-apps` | app catalog, trust-based merge, AUMID identity, injection-safe launching |
| `aether-sysinfo` | telemetry contract, capability reporting, delta/smoothing maths |
| `aether-widgets` | the 72 widget definitions and a capability-gated polling scheduler |
| `aether-ui` | notch state machine, dock layout, profiles, monitor geometry |
| `aether-automation` | enum-only actions, threshold rules, cooldowns, emergency stop |
| `aether-extensions` | strict manifest validation, permission gate, out-of-process JSON-lines protocol |
| `aether-security` | AES-256-GCM + Argon2id vault, archive guards, secret classification |
| `aether-platform` | Windows: D3D11/DComp/DXGI, launcher window, tray, capture, shell, telemetry, discovery, watchdog (stub elsewhere) |
| `aether-services` | reusable host facade: files, vault, index, automation rules, extensions, widgets |
| `aether-app` | the `AETHER` GUI binary and the `aether` console binary |

## Build (Windows)

```powershell
# Rust stable + MSVC build tools, then:
powershell -ExecutionPolicy Bypass -File scripts/build.ps1 -Release
# -> dist/AETHER.exe (GUI) and dist/aether-cli.exe (console)

powershell -ExecutionPolicy Bypass -File scripts/release.ps1
# -> additionally dist/AETHER-Setup.exe when Inno Setup 6 is installed
```

The installer is per-user by default (no elevation), adds Start Menu and optional
desktop shortcuts, offers a `--startup` sign-in entry, and runs `AETHER.exe --cleanup`
on uninstall so a reserved desktop area cannot outlive the app. Nothing here is
code-signed; the artifacts are labelled unsigned.

The release profile is size-tuned (`opt-level = "s"`, fat LTO, `panic = "abort"`,
stripped). Signing is **not** performed by these scripts; see
[docs/SECURITY.md](docs/SECURITY.md).

## Principles

1. **Native or nothing.** Win32, COM, D3D11, DirectComposition, DirectWrite, Shell APIs.
2. **Honest gaps.** A sensor that cannot be read reports *unavailable and why*, never `0`.
3. **Offline by default.** No telemetry, no cloud. Captured desktop pixels never leave the GPU.
4. **No injected code.** Extensions run out of process and are killed on protocol desync.
5. **Integrable.** [docs/INTEGRATION.md](docs/INTEGRATION.md) is the contract for reusing
   the engines from another application.

## Licence

MIT OR Apache-2.0. Third-party notices: [docs/THIRD_PARTY_LICENSES.md](docs/THIRD_PARTY_LICENSES.md).
