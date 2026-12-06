# Security

## Data handling

- **No telemetry, no cloud, no accounts.** AETHER makes no network request unless a
  widget you enabled needs one (e.g. the currency table is bundled and offline).
- **Captured desktop pixels never leave the GPU.** `win::backdrop` copies the duplicated
  frame into a private D3D11 texture on the device; there is no staging texture, no
  readback, no file, no upload. The glass shader samples it and nothing else.
- **Two hooks only.** `SetWindowsHookEx` is never used. Hotkeys use `RegisterHotKey`;
  window tracking uses `SetWinEventHook` (planned, not implemented).

## Vault

`aether-security::vault`:

- AES-256-GCM with a fresh 96-bit nonce per seal; the header (`AETHV1` + params) is
  authenticated as associated data, so parameter tampering fails the tag check.
- Argon2id at the OWASP baseline (19 MiB, t=2, p=1); parameters are stored in the header
  and validated against sane bounds before derivation, so a hostile file cannot ask for
  a 4 GiB derivation.
- Passphrases are zeroized after use; failures return a single error without
  distinguishing a corrupted tag from a wrong passphrase.
- Archive extraction guards reject traversal (`..`), absolute entries, symlinks and
  decompression bombs (`aether-security::guard`).

## Extensions

- Manifests are strictly validated: schema version, id charset, no wildcard
  permissions, entry point must resolve inside the extension directory, API version
  range enforced. Tested against a hostile manifest (`../../evil.exe`, `"*"`).
- Plugins run **out of process** and speak JSON lines with monotonic ids. A timeout or
  an out-of-order id kills the child process; there is no in-process dynamic loading.
- The permission gate is enforced by the host before any tool call is dispatched.

## Launching applications

`aether-apps::launch` never builds a command line by string concatenation: arguments are
quoted with the MSVCRT rules, targets are validated, and `ShellExecute`/`CreateProcess`
is called with a request the caller cannot inject into. Only documented verbs
(`open`, `runas`) are accepted.

## Signing

**Release binaries are not Authenticode-signed.** No code-signing certificate is
available in this environment, so `scripts/build.ps1` does not sign and no claim of a
signed binary is made. A signed release requires a certificate in the build
environment and `signtool sign /fd SHA256 /tr <timestamp> /td SHA256`.

## Reporting

Security issues: open a private advisory on the repository instead of a public issue.
Include the version from `aether version` (e.g. `0.1.0`) and the target triple.
