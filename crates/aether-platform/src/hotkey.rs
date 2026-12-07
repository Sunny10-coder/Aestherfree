//! Hotkey parsing shared by every host.
//!
//! The launcher hotkey is user-configurable in `aether.json` (`launcher.hotkey`).
//! Parsing lives here rather than in the Windows backend so the grammar is unit
//! tested on any host: the same spec string must always produce the same modifier
//! set and virtual-key code, or the launcher silently stops responding.
//!
//! Virtual-key codes are the documented Win32 values (`VK_*`). They are reproduced
//! as numbers so this module has no Windows dependency; `win::window` passes them
//! straight to `RegisterHotKey`.

/// A parsed global hotkey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Win32 virtual-key code.
    pub vk: u32,
    /// Canonical key name, e.g. `SPACE`, `K`, `F5`.
    pub key: &'static str,
}

/// Virtual-key codes used by the grammar.
pub mod vk {
    pub const SPACE: u32 = 0x20;
    pub const ESCAPE: u32 = 0x1B;
    pub const RETURN: u32 = 0x0D;
    pub const TAB: u32 = 0x09;
    pub const F1: u32 = 0x70;
    /// `F1`..=`F12` occupy a contiguous range.
    pub const F12: u32 = 0x7B;
}

impl Hotkey {
    /// Canonical `Ctrl+Alt+Key` form, used for logs and the launcher footer.
    pub fn label(&self) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.win {
            parts.push("Win");
        }
        parts.push(self.key);
        parts.join("+")
    }

    pub fn modifier_count(&self) -> usize {
        usize::from(self.ctrl)
            + usize::from(self.alt)
            + usize::from(self.shift)
            + usize::from(self.win)
    }
}

/// Parse `"Alt+Space"`, `"ctrl+shift+k"`, `"Win+F5"`, and similar.
///
/// At least one modifier is required: a bare key would be registered globally and
/// swallow that key system-wide, which is never what a user means.
pub fn parse(spec: &str) -> Result<Hotkey, String> {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut key: Option<(&'static str, u32)> = None;

    for raw in spec.split('+') {
        let part = raw.trim();
        if part.is_empty() {
            return Err(format!("hotkey {spec:?} has an empty component"));
        }
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" | "ctl" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "win" | "windows" | "super" | "meta" => win = true,
            _ => {
                if key.is_some() {
                    return Err(format!(
                        "hotkey {spec:?} binds more than one key ({part:?})"
                    ));
                }
                key = Some(parse_key(part)?);
            }
        }
    }

    let Some((name, vk)) = key else {
        return Err(format!("hotkey {spec:?} names no key"));
    };
    let hotkey = Hotkey {
        ctrl,
        alt,
        shift,
        win,
        vk,
        key: name,
    };
    if hotkey.modifier_count() == 0 {
        return Err(format!(
            "hotkey {spec:?} needs at least one modifier (Ctrl, Alt, Shift or Win)"
        ));
    }
    Ok(hotkey)
}

fn parse_key(part: &str) -> Result<(&'static str, u32), String> {
    let upper = part.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(number) = rest.parse::<u32>() {
            if (1..=12).contains(&number) {
                let name: &'static str = match number {
                    1 => "F1",
                    2 => "F2",
                    3 => "F3",
                    4 => "F4",
                    5 => "F5",
                    6 => "F6",
                    7 => "F7",
                    8 => "F8",
                    9 => "F9",
                    10 => "F10",
                    11 => "F11",
                    _ => "F12",
                };
                return Ok((name, vk::F1 + number - 1));
            }
        }
    }
    let mut chars = upper.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphabetic() || c.is_ascii_digit() {
            let name: &'static str = key_name(c)?;
            return Ok((name, c as u32));
        }
    }
    let name: &'static str = match upper.as_str() {
        "SPACE" | "SPACEBAR" => "SPACE",
        "ESC" | "ESCAPE" => "ESCAPE",
        "ENTER" | "RETURN" => "ENTER",
        "TAB" => "TAB",
        other => return Err(format!("unknown key {other:?} in hotkey")),
    };
    let code = match name {
        "SPACE" => vk::SPACE,
        "ESCAPE" => vk::ESCAPE,
        "ENTER" => vk::RETURN,
        _ => vk::TAB,
    };
    Ok((name, code))
}

fn key_name(c: char) -> Result<&'static str, String> {
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    if c.is_ascii_uppercase() {
        return LETTERS
            .get((c as u8 - b'A') as usize)
            .copied()
            .ok_or_else(|| format!("unsupported key {c:?}"));
    }
    if c.is_ascii_digit() {
        return DIGITS
            .get((c as u8 - b'0') as usize)
            .copied()
            .ok_or_else(|| format!("unsupported key {c:?}"));
    }
    Err(format!("unsupported key {c:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_default_parses() {
        let hk = parse("Alt+Space").unwrap();
        assert!(hk.alt && !hk.ctrl && !hk.shift && !hk.win);
        assert_eq!(hk.vk, vk::SPACE);
        assert_eq!(hk.label(), "Alt+SPACE");
    }

    #[test]
    fn modifiers_are_case_insensitive_and_order_independent() {
        let a = parse("ctrl+alt+space").unwrap();
        let b = parse("ALT + Control + Space").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.vk, vk::SPACE);
        assert!(a.ctrl && a.alt);
    }

    #[test]
    fn letters_digits_and_function_keys_map_to_their_vk_codes() {
        assert_eq!(parse("Ctrl+K").unwrap().vk, 'K' as u32);
        assert_eq!(parse("Ctrl+7").unwrap().vk, '7' as u32);
        assert_eq!(parse("Shift+F5").unwrap().vk, vk::F1 + 4);
        assert_eq!(parse("Win+F12").unwrap().vk, vk::F12);
        assert_eq!(parse("Ctrl+Enter").unwrap().vk, vk::RETURN);
    }

    #[test]
    fn hostile_specs_are_rejected() {
        assert!(parse("Space").is_err(), "bare key must be refused");
        assert!(parse("Ctrl+").is_err());
        assert!(parse("+Space").is_err());
        assert!(parse("Hyper+Space").is_err());
        assert!(parse("Ctrl+Space+K").is_err());
        assert!(parse("Ctrl+F13").is_err());
        assert!(parse("Ctrl+nope").is_err());
        assert!(parse("").is_err());
    }
}
