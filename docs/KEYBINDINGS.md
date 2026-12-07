# Keybindings

These are the defaults the configuration schema carries, and they are what the
launcher actually registers and handles today
(`aether-platform::win::window`).

| Action | Default | Implementation |
|---|---|---|
| Show/hide launcher | `Alt+Space` (falls back to `Ctrl+Alt+Space`) | `RegisterHotKey`; the label that registered is shown in the panel footer |
| Type to filter | any printable character | `WM_CHAR` into the query, re-ranked per keystroke |
| Delete a character | `Backspace` | |
| Move selection | `↑` `↓`, `PageUp` `PageDown`, `Home` `End`, mouse wheel | |
| Select with the mouse | hover; click opens | hit-testing against the rendered row rectangles |
| Open the selection | `Enter` or click | `ShellExecuteW` "open" — shortcuts resolve, documents open in their handler, folders open in Explorer |
| Open a path | type it and press `Enter` | a path that exists becomes an `Open …` row at the top |
| Next glass preset | `Ctrl+P` | cycles all twelve presets and saves `appearance.material` |
| Rescan applications | `Ctrl+R` | re-runs Start Menu and registry discovery |
| Hide the panel | `Esc` | also releases desktop duplication while hidden |
| Quit | `Ctrl+Q` (or the tray menu) | removes the tray icon and hotkey |

## Tray menu

Left click toggles the panel. Right click opens: Show launcher · Glass preset · Rescan
applications · Open diagnostics · Open log folder · Quit.

## Configuration

Hotkeys live in `aether.json` under `launcher.hotkey`:

```json
{ "launcher": { "hotkey": "Ctrl+Shift+Space" } }
```

Grammar: one or more modifiers (`Ctrl`, `Alt`, `Shift`, `Win`) plus a key (`A`–`Z`,
`0`–`9`, `F1`–`F12`, `Space`, `Enter`, `Tab`, `Esc`). At least one modifier is
required; a bare key would be swallowed system-wide.

- Config location: `%LOCALAPPDATA%\AetherOS\aether.json` (or `AetherData\` next to the
  executable in portable mode, marked by `aether.portable`).
- Unknown fields are rejected, so a typo cannot silently disable a binding.
- If the configured chord is already owned by another application, registration falls
  back to `Ctrl+Alt+Space` and the fallback is written to the diagnostics log, the
  footer, and `diagnostics.txt`. It is never silent.
