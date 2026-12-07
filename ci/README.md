# CI workflow

`ci/windows.yml` is the current Windows pipeline. GitHub only runs workflows from
`.github/workflows/`, and updating that path requires a token with the `workflow`
scope — the token available to this repository's automation does not have it, so the
file cannot be promoted from a script here.

To enable it (one command, then commit):

```bash
cp ci/windows.yml .github/workflows/windows.yml
git add .github/workflows/windows.yml
git commit -m "ci: build the installer and test install, startup, first frame and uninstall"
git push
```

Or create a personal access token with the `workflow` scope and push the change
directly. Without the scope, GitHub rejects any push that touches
`.github/workflows/`:

```
refusing to allow a Personal Access Token to create or update workflow
`.github/workflows/windows.yml` without `workflow` scope
```

## What the workflow does

1. `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace`, `selftest` for
   the Windows target;
2. validates `scripts/*.ps1` (AST parse + PSScriptAnalyzer) and proves the smoke test
   rejects an empty `-Setup` argument;
3. builds `AETHER.exe` (GUI subsystem) and `aether-cli.exe` (console) in release, both
   named explicitly, and fails if an `aether.exe` appears (Windows would treat it as
   the same file as `AETHER.exe`);
3. runs `AETHER.exe --selftest-window 20 --report selftest-window.json`, which creates
   the real composition window, renders twenty frames through the five-pass shader
   pipeline and prints the JSON report;
5. stages the portable package in its own directory and asserts the installer did not
   leak into it;
6. installs Inno Setup 6 from Chocolatey and builds `AETHER-Setup.exe`;
7. runs `scripts/smoke-test.ps1`: silent install, both executables present and
   distinct, Start Menu shortcut, `--startup` autostart value, GUI startup, tray
   startup, first-frame rendering with explicit non-zero pixel assertions, the console
   self-test, silent uninstall, and removal of both executables, the shortcut and the
   autostart value;
8. zips only the staged portable directory, verifies the archive contents, and uploads
   both artifacts with `retention-days: 7` and no `target/` cache.

## Known environment caveat

The hosted runner has no GPU and no interactive desktop session. The pipeline check
falls back to WARP and the offscreen readback assert; desktop duplication is expected
to report unavailable, so the launcher uses its acrylic fallback there. The report's
`hardware` and `capture` fields record exactly what happened on the runner.
