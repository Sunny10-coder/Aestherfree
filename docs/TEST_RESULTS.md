# Test results

Host: Linux (x86_64-unknown-linux-gnu), Rust stable, `cargo` from rustup 1.100.1.
Windows targets installed: `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`.
**No Windows machine and no MSVC linker/C compiler were available, so no Windows binary
was produced and no Windows code was executed.**

## Unit tests — `cargo test --workspace`

| Suite | Tests |
|---|---|
| `aether-core` | 29 |
| `aether-glass` | 20 |
| `aether-search` | 42 |
| `aether-files` | 37 |
| `aether-indexer` | 12 |
| `aether-apps` | 13 |
| `aether-sysinfo` | 15 |
| `aether-widgets` | 16 |
| `aether-ui` | 28 |
| `aether-automation` | 11 |
| `aether-extensions` | 17 |
| `aether-security` | 13 |
| `aether-platform` (host stub) | 2 |
| **Total** | **255 passed, 0 failed** (27 suites `ok`) |

## Cross-crate self-test — `cargo run -p aether-app -- selftest`

```
  PASS  config round-trip
  PASS  glass presets and uniforms
  PASS  search ranking
  PASS  real file operations
  PASS  search index
  PASS  72 widgets and scheduler
  PASS  notch state machine
  PASS  vault seal/open
  PASS  extension manifest rejection
  PASS  automation emergency stop
  PASS  platform report

11 checks, 0 failed (linux (host stub))
```

These are real operations, not mocks: a config file is written and re-read, a file is
copied and both copies hashed, a SQLite index is populated and queried, a real
Argon2id vault is sealed and opened (and a wrong passphrase is rejected).

## Windows type-check — `cargo check -p aether-platform --target x86_64-pc-windows-msvc`

Passes with no errors (warnings only, from workspace dependency metadata). This covers
the D3D11/DXGI/DirectComposition device, the five-pass glass pipeline, DXGI Desktop
Duplication capture, hotkeys, AppBar reservation, window queries, DPI, the telemetry
provider, registry/Start-Menu discovery, the watchdog, the Direct2D/DirectWrite text
pass (`win::text`) and the launcher window with its message loop (`win::window`).

A successful type-check is not execution: none of that Windows code has ever run.

`cargo check -p aether-app --target x86_64-pc-windows-msvc` **could not run**: the
bundled SQLite build script (`libsqlite3-sys`) needs a C compiler for the MSVC target
and none exists here. This is an environment limitation, not a code failure; the same
crates build and test normally on the host.

## Not tested (and not claimed)

- Any Windows code path at runtime: window creation, composition, shader compilation on
  a real driver, capture, hotkeys, AppBar behaviour, process enumeration.
- The launcher panel itself: the window, message loop, DirectWrite text and glass wiring
  exist and compile, but the panel has never been opened, drawn or typed into. Whether
  the glass shaders compile on a real driver, whether the D2D target binds to the flip
  model back buffer, and whether the panel is legible over a live backdrop are all
  **unverified**. Pressing Enter does not launch the selected application.
- File-manager window, dock, notch and task-manager windows do not exist yet (see
  CAPABILITY_MATRIX.md).
- Performance targets (memory, warm-launch latency, idle CPU): never measured.
- `scripts/build.ps1`, `scripts/release.ps1`, `scripts/installer.iss`: written, never
  executed.
- `.github/workflows/windows.yml`: runs on GitHub Actions. The first run failed at the
  Clippy step on lints that were then fixed; the run on commit `807d4d2` finished green on
  Windows: format, clippy (`-D warnings`), `cargo test --workspace`, `aether selftest`,
  doctor (allowed to fail), release build and packaging. The packaged artifact is
  labelled `AETHER-x86_64-pc-windows-msvc-unsigned` / `UNSIGNED.txt`; nothing in this
  repository is code-signed.
- Code signing: no certificate, therefore no signed artifact and no claim of one.

## Reproduce

```bash
cargo test --workspace
cargo run -p aether-app -- selftest
cargo check -p aether-platform --target x86_64-pc-windows-msvc
```
