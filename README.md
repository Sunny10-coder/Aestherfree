# AETHER OS

A native Windows desktop enhancement suite written in Rust: a glass-effect launcher,
file manager, dock, dynamic notch, task manager, window manager, 72 widgets, an
extension SDK and an automation engine — one process, no Electron, no WebView, no
bundled browser, no telemetry.

> **Status: engine complete, Windows shell incomplete.** The platform-independent
> engine (config, search, indexing, file operations, glass optics, widgets, notch/dock
> logic, automation, extensions, vault) is implemented and unit-tested. The Windows
> layer (D3D11 glass pipeline, DirectComposition device, DXGI capture, hotkeys, AppBar,
> telemetry, application discovery) is written and **type-checks for
> `x86_64-pc-windows-msvc` but has never been executed** — this repository was
> developed on a Linux host with no Windows machine. The visible shell (window loops,
> text rendering, panels) is not implemented yet. Read
> [docs/CAPABILITY_MATRIX.md](docs/CAPABILITY_MATRIX.md) before believing any feature
> claim, and see [docs/TEST_RESULTS.md](docs/TEST_RESULTS.md) for exactly what was run.

## What runs today

```bash
cargo run -p aether-app -- selftest      # 11 cross-crate checks, real temp files
cargo run -p aether-app -- doctor        # what this machine can do
cargo run -p aether-app -- capabilities  # telemetry capability matrix
cargo test --workspace                   # 255 unit tests
```

`aether run` refuses to start on a non-Windows host instead of faking a desktop.

## Layout

14 crates, one binary:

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
| `aether-platform` | Windows: D3D11/DComp/DXGI, shell, telemetry, discovery, watchdog (stub elsewhere) |
| `aether-app` | the `aether` binary: self-test, doctor, capability report |

## Build (Windows)

```powershell
# Rust stable + MSVC build tools, then:
powershell -ExecutionPolicy Bypass -File scripts/build.ps1 -Release
# -> dist/AETHER.exe
```

The release profile is size-tuned (`opt-level = "s"`, fat LTO, `panic = "abort"`,
stripped). Signing is **not** performed by these scripts; see
[docs/SECURITY.md](docs/SECURITY.md).

## Principles

1. **Native or nothing.** Win32, COM, D3D11, DirectComposition, DirectWrite, Shell APIs.
2. **Honest gaps.** A sensor that cannot be read reports *unavailable and why*, never `0`.
3. **Offline by default.** No telemetry, no cloud. Captured desktop pixels never leave the GPU.
4. **No injected code.** Extensions run out of process and are killed on protocol desync.

## Licence

MIT OR Apache-2.0. Third-party notices: [docs/THIRD_PARTY_LICENSES.md](docs/THIRD_PARTY_LICENSES.md).
