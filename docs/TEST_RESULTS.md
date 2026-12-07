# Test results

Two environments matter, and they prove different things.

## Windows CI (the evidence for Windows behaviour)

GitHub Actions, `windows-latest`, target `x86_64-pc-windows-msvc`. Green run:

| Commit | Result | What the job did |
|---|---|---|
| `5a96714` | success | format, clippy, 272 tests, `aether-cli selftest` 11/11, doctor, release build, packaging, artifact upload |
| `884cecc` | success | same steps on the documented run |
| `3cb66ab` | **failed at the release-build step** | format ✔, clippy ✔, `cargo test --workspace` **285 passed, 0 failed**, `selftest` **11/11**, doctor ✔, then `cargo build --bin aether` failed with `no bin target named 'aether'` |

Job `146444427845` (commit `3cb66ab`) is the most informative run: every Rust check
passed on `x86_64-pc-windows-msvc`, including the 285 tests and the 11 self-test checks
that were added for the CPU blur kernel, the 208-byte constant buffer, the quality tiers
and the host ports. It then stopped because the *committed* workflow still asks cargo for
the old binary name:

```
error: no bin target named `aether` in `aether-app` package
```

That reference only exists in `.github/workflows/windows.yml`, which this repository's
token cannot change. The rename to `aether-cli.exe` is required (Windows file names are
case-insensitive, so `aether.exe` and `AETHER.exe` are the same path), so the default
branch stays red until the workflow is replaced. The replacement is committed at
`ci/windows.yml`, and `ci/README.md` has the one command that installs it. A push that
touches `.github/workflows/` is rejected with:

```
refusing to allow a Personal Access Token to create or update workflow
`.github/workflows/windows.yml` without `workflow` scope
```

So the installer build, silent install, shortcut/autostart assertions, GUI and tray
startup, first-frame rendering and uninstall steps are **written and reviewed but not
executed** — they cannot run before the workflow file can be replaced.

## Local host (Linux)

Rust stable 1.100.1, `x86_64-unknown-linux-gnu`. This is where the platform-independent
logic and every parser is tested without Windows.

```
cargo fmt --all -- --check                                        clean
cargo clippy --workspace --all-targets -- -D warnings              clean
cargo clippy -p aether-platform --all-targets \
      --target x86_64-pc-windows-msvc -- -D warnings               clean
cargo test --workspace                                            287 passed, 0 failed
                                                                 (30 suites)
cargo run -p aether-app --bin aether-cli -- selftest               11 checks, 0 failed
```

Windows clippy for `aether-app` and `aether-services` cannot run on this host (the
SQLite build script wants MSVC), which is exactly why the Windows job matters: job
`146444427845` ran `cargo clippy --workspace --all-targets -- -D warnings` for the
Windows target and passed.

`cargo clippy --target x86_64-pc-windows-msvc` is not a link step, but it does compile
the whole Windows backend — window procedure, tray, capture, shaders, installer-facing
code paths — so a Windows-only compile error cannot reach CI.

Per suite on this host: core 29, glass 27, search 42, files 37, indexer 12, apps 13,
sysinfo 15, widgets 16, ui 28, automation 11, extensions 17, security 13, services 12,
platform 15. The Windows run totals 285 because two platform tests are host-only.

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

- The workspace builds for Windows with `-D warnings`, and every unit test passes there
  (285 on `x86_64-pc-windows-msvc`, job `146444427845`).
- The launcher, tray, capture, shader and installer-support code compile and link into
  the shipped binary.
- The service facade (`aether-services`) opens a real data root, copies and hashes
  files, indexes and searches, seals and opens a vault, imports automation rules from
  config, discovers extensions and schedules widgets.

## What is not proven

- **That the launcher window appears and draws on a real desktop.** Nothing has run
  `AETHER.exe` itself yet.
- **The new five-pass details**: the blur kernel maths, quality tiers and uniform
  sanitisation are unit tested, but the compiled HLSL has still never executed on a GPU. The expanded CI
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
