# Test results

Two environments matter, and they prove different things.

## Windows CI (the evidence for Windows behaviour)

GitHub Actions, `windows-latest`, target `x86_64-pc-windows-msvc`. Green run:

| Commit | Result | Steps that ran |
|---|---|---|
| `5a96714` | **success** | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `aether-cli selftest`, `aether-cli doctor` (informational), release build, packaging, artifact upload |

That run is the first time any Windows code in this repository was executed. It covers
the whole workspace compiling and linking with MSVC, the 272 unit tests, the 11
cross-crate self-test checks, and the release binary being produced and uploaded.

The workflow that ran there is the previous, narrower pipeline. The expanded pipeline
(installer build, silent install, shortcut and autostart assertions, GUI and tray
startup, first-frame rendering, silent uninstall) is written and committed at
`ci/windows.yml`. GitHub rejects updates to `.github/workflows/` with the token
available to this repository (`refusing to allow a Personal Access Token to create or
update workflow ... without 'workflow' scope`), and the GitHub integration returned
403 for the same path. So those steps are **not executed yet** — see `ci/README.md`
for the one command that enables them.

## Local host (Linux)

Rust stable 1.100.1, `x86_64-unknown-linux-gnu`. This is where the platform-independent
logic and every parser is tested without Windows.

```
cargo fmt --all -- --check                                        clean
cargo clippy --workspace --all-targets -- -D warnings              clean
cargo clippy -p aether-platform --all-targets \
      --target x86_64-pc-windows-msvc -- -D warnings               clean
cargo test --workspace                                            272 passed, 0 failed
cargo run -p aether-app --bin aether-cli -- selftest               11 checks, 0 failed
```

`cargo clippy --target x86_64-pc-windows-msvc` is not a link step, but it does compile
the whole Windows backend — window procedure, tray, capture, shaders, installer-facing
code paths — so a Windows-only compile error cannot reach CI.

Per suite: core 29, glass 23, search 42, files 37, indexer 12, apps 13, sysinfo 15,
widgets 16, ui 28, automation 11, extensions 17, security 13, services 8, platform 15.

## Cross-crate self-test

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

11 checks, 0 failed
```

These perform real work: a config file is written and re-read, a file is copied and both
copies hashed, a SQLite index is populated and queried, a real Argon2id + AES-GCM vault
is sealed and opened (and a wrong passphrase is rejected). The glass check now also
asserts the 160-byte constant buffer, per-pass blur axis, backdrop-region mapping and
reveal/mode uniforms.

## What is proven, precisely

- The workspace builds for Windows with `-D warnings`, and every unit test passes there.
- The launcher, tray, capture, shader and installer-support code compile and link into
  the shipped binary.
- The service facade (`aether-services`) opens a real data root, copies and hashes
  files, indexes and searches, seals and opens a vault, imports automation rules from
  config, discovers extensions and schedules widgets.

## What is not proven

- **That the launcher window appears and draws on a real desktop.** The expanded CI
  pipeline contains exactly that test (`AETHER.exe --selftest-window`, which creates the
  composition window, renders frames and reads pixels back from the five-pass
  pipeline), but it cannot run until the workflow file can be updated.
- **The installer.** `scripts/installer.iss` and `scripts/smoke-test.ps1` exist and are
  reviewed, but `AETHER-Setup.exe` has not been built here (no Windows host, no Inno
  Setup) and the install/startup/uninstall assertions have not executed.
- **Input handling**: keyboard and mouse selection, Enter/click launching, typed-path
  opening, the tray menu. Written and type-checked; CI cannot synthesise input.
- **Desktop capture**: duplication does not exist in a CI session, so only the acrylic
  fallback would run there. Real refraction over a live wallpaper is unverified.
- **Performance targets** (≤120 MB, <100 ms warm launch, idle CPU): not measured.
- **Code signing**: no certificate, therefore no signed artifact and no claim of one.
  Every artifact carries `UNSIGNED.txt`.
- `scripts/build.ps1` and `scripts/release.ps1`: not executed here; the equivalent
  steps run in the workflow.

## Reproduce

```bash
cargo test --workspace
cargo run -p aether-app --bin aether-cli -- selftest
cargo clippy -p aether-platform --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

On Windows, after installing Inno Setup 6:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/release.ps1
powershell -ExecutionPolicy Bypass -File scripts/smoke-test.ps1 -Setup dist/AETHER-Setup.exe
```
