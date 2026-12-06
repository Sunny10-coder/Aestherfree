# Third-party licences

AETHER is licensed MIT OR Apache-2.0. It links the following crates (versions as
resolved in `Cargo.lock`):

| Crate | Licence | Used for |
|---|---|---|
| `serde`, `serde_json` | MIT OR Apache-2.0 | config and manifest serialisation |
| `toml` | MIT OR Apache-2.0 | workspace-level dependency (reserved for import/export) |
| `sha2` | MIT OR Apache-2.0 | SHA-256 for file verification and manifests |
| `rusqlite` (bundled SQLite) | MIT; SQLite itself public domain | file index |
| `aes-gcm` | MIT OR Apache-2.0 | vault encryption |
| `argon2` | MIT OR Apache-2.0 | vault key derivation |
| `zeroize` | MIT OR Apache-2.0 | wiping key material |
| `windows` | MIT OR Apache-2.0 | Win32/D3D11/DXGI/DirectComposition bindings (Windows only) |

No GPL, AGPL or source-available-only dependency is linked. No font, icon set, sound or
image asset from a third party is bundled: every visual is drawn from tokens defined in
`aether-core::tokens`.

`cargo tree --workspace` (or `cargo deny check licenses` in the Windows CI job) is the
authoritative list for a given commit.
