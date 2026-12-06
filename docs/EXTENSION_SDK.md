# AETHER extension SDK

Extensions are separate executables. AETHER never loads extension code into its own
process and never injects a DLL into another one.

## Layout

```
MyWidget/
  manifest.json
  my-widget.exe      # any language, must speak the protocol below
```

## manifest.json

```json
{
  "id": "com.example.now-playing-plus",
  "name": "Now Playing Plus",
  "version": "1.2.0",
  "api_version": "0.1.0",
  "entry": "my-widget.exe",
  "permissions": ["widget.publish", "media.read"],
  "description": "Album art, lyrics and a queue view for the notch."
}
```

Rules enforced by `aether-extensions::manifest`:

| Rule | Rejection |
|---|---|
| `id` matches `^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$`, 3–64 chars | `InvalidId` |
| `version` and `api_version` are `MAJOR.MINOR.PATCH` | `InvalidVersion` |
| `api_version` major equals the host major, minor ≤ host minor | `IncompatibleApi` |
| `entry` is a relative path that resolves **inside** the extension folder | `EntryEscapes` |
| entry exists on disk | `EntryMissing` |
| permissions are known names; `*` and wildcards are rejected | `UnknownPermission` |
| no duplicate permissions, at most 16 | `TooManyPermissions` |

Permissions: `widget.publish`, `notch.publish`, `launcher.query`, `files.read`,
`files.write` (asks the user, per call), `media.read`, `media.control`,
`settings.read`, `settings.write`, `network.outbound` (explicitly labelled in the UI),
`processes.read`.

## Protocol

One JSON object per line on stdin/stdout. The host writes a request, the plugin writes
exactly one response with the same `id`:

```json
{"id":7,"method":"widget.render","params":{"width":240,"height":120,"dpi":1.5}}
{"id":7,"ok":true,"result":{"text":"No track"}}
```

- Requests carry a monotonically increasing `id`; a response with a different id, or a
  second response for the same id, is a protocol desync and the plugin is killed.
- A request that does not answer within the host timeout is killed.
- Exceeding the line budget (64 KiB) is a protocol error.
- Only methods granted by the manifest's permissions are dispatched at all.

## Host API surface (v0.1.0)

| Method | Permission | Returns |
|---|---|---|
| `widget.render` | `widget.publish` | widget payload |
| `notch.publish` | `notch.publish` | acknowledgement |
| `launcher.query` | `launcher.query` | candidate list |
| `media.state` | `media.read` | track, artist, position |
| `settings.get` / `settings.set` | `settings.read` / `settings.write` | value |

Anything else is rejected with `unknown_method`; the plugin cannot call arbitrary host
functions.

## Development

```bash
aether-extensions  # see crates/aether-extensions for the host implementation
cargo test -p aether-extensions
```

The unit tests cover manifest rejection, the permission gate, id/desync handling,
timeouts and directory discovery. The marketplace client is not implemented.
