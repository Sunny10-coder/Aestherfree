# Keybindings

These are the defaults the configuration schema carries. Hotkey *registration* is
implemented in `aether-platform::win::shell` (`RegisterHotKey`). No UI consumes them yet,
because the shell window loop is not implemented — see
[CAPABILITY_MATRIX.md](CAPABILITY_MATRIX.md).

| Action | Default | Notes |
|---|---|---|
| Launcher | `Alt+Space` | toggles the search panel |
| File manager | `Alt+E` | opens the file manager at home |
| Quick control center | `Alt+Q` | |
| Task manager | `Ctrl+Shift+Esc` | reserved for Windows; AETHER uses `Alt+T` |
| Widget board | `Alt+W` | |
| Notch expand | `Alt+N` | |
| Lock vault | `Alt+L` | |
| Automation emergency stop | `Ctrl+Alt+Shift+X` | stops every rule immediately |
| Settings | `Alt+,` | |
| Dismiss / back | `Esc` | |
| Navigate results | `↑` `↓` / `Ctrl+P` `Ctrl+N` | |
| Activate result | `Enter` | |
| Reveal in file manager | `Ctrl+Enter` | |
| Run as administrator | `Ctrl+Shift+Enter` | `runas` verb |
| Launcher sigils | `=` math · `>` commands · `f ` files · `w ` web · `?` help | parsed by `aether-search::query` |

## Configuration

Hotkeys live in `%APPDATA%\Aether\config.json` under `general.hotkeys`. The file is
versioned (`version: 1`); unknown fields are rejected so a typo cannot silently disable
a binding. A chord that fails to register (already owned by another application) is
reported in Settings > Diagnostics with the Win32 error, instead of failing silently.
