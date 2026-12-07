# Integrating AETHER with Aesther

AETHER is split so another application can reuse its engines without adopting the
launcher UI. This document is the contract for `Sunny10-coder/Aesther` (or any other
host): what is reusable today, what each interface guarantees, and what is not there.

## The one entry point

Add the facade crate:

```toml
[dependencies]
aether-services = { path = "crates/aether-services" }
```

```rust
use aether_services::Services;

let services = Services::open_default()?;   // %LOCALAPPDATA%\AetherOS or portable
// ... or Services::open(Path::new("D:/AetherData")) for an explicit root
```

`Services::open` creates the standard layout (`logs/`, `cache/`, `extensions/`,
`themes/`, `backups/`), loads and migrates `aether.json`, and refuses to continue if the
configuration is unreadable. There is deliberately no second way to open the data root:
two roots is how settings and indexes drift apart.

## Interfaces

| Need | Call | Returns | Guarantees |
|---|---|---|---|
| File copy | `copy_file(from, to, policy)` | SHA-256 of the copy | Conflict policy is explicit (`Overwrite`, `Skip`, `Rename`, `Fail`); the copy is hashed after writing, so a caller can verify without re-reading |
| Hashing | `hash(path)` | hex SHA-256 | Streaming, no whole-file allocation |
| File index | `index()` | `IndexStore` | SQLite at `<root>/index.sqlite3`; schema is created on first open |
| Index search | `search_files(term, limit)` | `Vec<FileRow>` | Prefix match on the indexed name; ranked by the same scorer the launcher uses |
| Encrypted vault | `seal_secret(pass, bytes)` / `open_secret(pass, blob)` | self-describing blob / plaintext | AES-256-GCM with an Argon2id key (64 MiB, 3 passes). Wrong passphrase and tampering are rejected, never returned as garbage |
| Automation | `automation()` | `(Engine, problems)` | Rules come from `config.automation.rules`; unparsable rules are returned as problems and skipped |
| Rule grammar | `parse_trigger`, `parse_action` | typed `Trigger` / `Action` | `app-launched:slack.exe`, `cpu-above:90`, `schedule:09:30`; actions `open-app`, `notify`, `switch-profile`, `set-setting key=value`, `move-files from\|to\|suffix` |
| Extensions | `extensions()` | `Vec<InstalledExtension>` | Invalid manifests are reported with `problem`, not silently dropped |
| Widgets | `widgets()` | `Scheduler` | Enabled/visible state applied from config; poll floor and hidden-suspend respected |
| Diagnostics | `diagnostics()` | `Option<Diagnostics>` | Redacted log + `diagnostics.txt` snapshot in the data root |
| Config | `config()`, `config_mut()`, `save_config()` | `AetherConfig` | Atomic write; unknown keys rejected; versioned migrations |

Each engine is also usable directly (`aether-indexer`, `aether-security`, `aether-files`,
`aether-automation`, `aether-extensions`, `aether-widgets`). The facade exists so a host
does not have to discover that list.

## Host requirements

- Rust stable (workspace MSRV 1.80), 64-bit.
- Windows 10 1809+ for the graphical shell; the service crates build and run on any
  host, which is why their tests run in Linux CI.
- No network, no telemetry, no account. The vault key never leaves memory in plaintext.

## What a host must not do

- Do not open `aether.json` with your own parser and write it back: `save_config` is
  atomic and the loader migrates older versions.
- Do not pass a user-supplied string to `automation` as a raw command. `Action::RunApprovedCommand`
  names an approved command id; the engine never accepts a command line.
- Do not treat `extensions()` entries as trusted because they appear: check `enabled`
  and read `problem`. Executable plugins run out of process with a timeout and are
  killed on protocol desync.
- Do not read captured desktop pixels. Capture lives on the GPU inside
  `aether-platform`; there is no readback API by design.

## Versioning

`aether-services` follows the workspace version. A breaking change to any signature
above bumps the minor version until 1.0 and is listed in the release notes. The
extension manifest carries its own `api_version` (`HOST_API_VERSION`) and is versioned
independently.

## Not available yet

- A C ABI or a network/IPC surface. Integration is by linking the crates.
- The file manager, dock, notch and task-manager windows. Their layout and state
  machines exist in `aether-ui`; the windows do not.
- Automation *execution*: `Engine` plans `PlannedAction`s; the host executes them.
  AETHER's launcher does not execute them either.
