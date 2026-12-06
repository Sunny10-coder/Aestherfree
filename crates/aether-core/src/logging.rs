//! Diagnostics logging with mandatory redaction.
//!
//! AETHER must never write credentials, tokens or personal paths into a log that a
//! user may attach to a bug report. `Redactor` performs substring-level redaction on
//! every record before any sink sees it.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
            Level::Trace => "TRACE",
        }
    }

    pub fn parse(s: &str) -> Option<Level> {
        match s.to_ascii_lowercase().as_str() {
            "error" => Some(Level::Error),
            "warn" | "warning" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "debug" => Some(Level::Debug),
            "trace" => Some(Level::Trace),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub level: Level,
    pub target: &'static str,
    pub message: String,
}

impl Record {
    pub fn format(&self) -> String {
        format!(
            "[{}] {}: {}",
            self.level.as_str(),
            self.target,
            self.message
        )
    }
}

pub struct Redactor {
    home: Option<String>,
    user: Option<String>,
    enabled: bool,
}

impl Redactor {
    pub fn new(enabled: bool) -> Self {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok()
            .filter(|s| s.len() > 3);
        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .ok()
            .filter(|s| s.len() > 1 && s.to_ascii_lowercase() != "root");
        Self {
            home,
            user,
            enabled,
        }
    }

    pub fn redact(&self, input: &str) -> String {
        if !self.enabled {
            return input.to_string();
        }
        let mut out = input.to_string();

        // 1. Credential-bearing values are removed wholesale.
        for (prefix, mask) in [
            ("sk-", "sk-[redacted]"),
            ("ghp_", "ghp_[redacted]"),
            ("gho_", "gho_[redacted]"),
            ("github_pat_", "github_pat_[redacted]"),
            ("xoxb-", "xoxb-[redacted]"),
            ("AIza", "AIza[redacted]"),
            ("Bearer ", "Bearer [redacted]"),
        ] {
            out = mask_prefix(&out, prefix, mask);
        }
        for key in ["password", "passwd", "token", "secret", "api_key", "apikey"] {
            out = mask_key_value(&out, key);
        }
        // 2. E-mail local parts are not diagnostic information.
        out = mask_emails(&out);
        // 3. Personal directory names become placeholders.
        if let Some(home) = &self.home {
            out = replace_ci(&out, home, "%USERPROFILE%");
            let escaped = home.replace('\\', "\\\\");
            out = replace_ci(&out, &escaped, "%USERPROFILE%");
        }
        if let Some(user) = &self.user {
            let needle = format!("\\Users\\{user}");
            out = replace_ci(&out, &needle, "\\Users\\%USERNAME%");
            let needle_fwd = format!("/home/{user}");
            out = replace_ci(&out, &needle_fwd, "/home/%USERNAME%");
        }
        out
    }
}

fn replace_ci(hay: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return hay.to_string();
    }
    let lower_hay = hay.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    while let Some(pos) = lower_hay[i..].find(&lower_needle) {
        let start = i + pos;
        out.push_str(&hay[i..start]);
        out.push_str(replacement);
        i = start + needle.len();
    }
    out.push_str(&hay[i..]);
    out
}

fn is_token_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '"' | '\'' | ',' | ';' | ')' | ']' | '}')
}

fn mask_prefix(hay: &str, prefix: &str, mask: &str) -> String {
    let mut out = String::with_capacity(hay.len());
    let mut rest = hay;
    while let Some(pos) = rest.find(prefix) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + prefix.len()..];
        // Consume the token body (after the prefix, so "Bearer " masks the token).
        let body: String = after.chars().take_while(|c| is_token_char(*c)).collect();
        if body.len() >= 4 {
            out.push_str(mask);
            rest = &after[body.len()..];
        } else {
            out.push_str(prefix);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn mask_key_value(hay: &str, key: &str) -> String {
    let lower = hay.to_ascii_lowercase();
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    while let Some(pos) = lower[i..].find(key) {
        let start = i + pos;
        out.push_str(&hay[i..start]);
        out.push_str(&hay[start..start + key.len()]);
        let mut j = start + key.len();
        // Skip whitespace, then require an explicit `=` or `:` separator. Without
        // it "secret.txt" would be mistaken for a secret value.
        while j < hay.len() && matches!(hay.as_bytes()[j] as char, ' ' | '\t') {
            out.push(hay.as_bytes()[j] as char);
            j += 1;
        }
        if j >= hay.len() || !matches!(hay.as_bytes()[j] as char, '=' | ':') {
            i = start + key.len();
            continue;
        }
        out.push(hay.as_bytes()[j] as char);
        j += 1;
        while j < hay.len() && matches!(hay.as_bytes()[j] as char, ' ' | '\t') {
            out.push(hay.as_bytes()[j] as char);
            j += 1;
        }
        let value: String = hay[j..].chars().take_while(|c| is_token_char(*c)).collect();
        if value.len() >= 4 {
            out.push_str("[redacted]");
            i = j + value.len();
        } else {
            i = j;
        }
    }
    out.push_str(&hay[i..]);
    out
}

fn mask_emails(hay: &str) -> String {
    let mut out = String::with_capacity(hay.len());
    let chars: Vec<char> = hay.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '@' {
            // Walk back over the local part.
            let mut start = i;
            while start > 0
                && (chars[start - 1].is_alphanumeric()
                    || matches!(chars[start - 1], '.' | '_' | '+' | '-'))
            {
                start -= 1;
            }
            let mut end = i + 1;
            while end < chars.len()
                && (chars[end].is_alphanumeric() || matches!(chars[end], '.' | '-'))
            {
                end += 1;
            }
            if start < i && end > i + 1 {
                // Trim what was already emitted for the local part.
                let emitted = out.chars().count();
                let local_len = i - start;
                let keep = emitted.saturating_sub(local_len);
                let kept: String = out.chars().take(keep).collect();
                out = kept;
                out.push_str("***@");
                for ch in &chars[i + 1..end] {
                    out.push(*ch);
                }
                i = end;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Bounded ring buffer used by the diagnostics panel.
pub struct RingSink {
    capacity: usize,
    records: Mutex<VecDeque<Record>>,
}

impl RingSink {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            records: Mutex::new(VecDeque::with_capacity(capacity.max(1))),
        }
    }

    pub fn push(&self, record: Record) {
        if let Ok(mut q) = self.records.lock() {
            if q.len() == self.capacity {
                q.pop_front();
            }
            q.push_back(record);
        }
    }

    pub fn snapshot(&self) -> Vec<Record> {
        self.records
            .lock()
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.records.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct Logger {
    max_level: Level,
    redactor: Redactor,
    ring: RingSink,
    stderr: bool,
}

impl Logger {
    pub fn new(max_level: Level, redact: bool) -> Self {
        Self {
            max_level,
            redactor: Redactor::new(redact),
            ring: RingSink::new(2048),
            stderr: cfg!(debug_assertions),
        }
    }

    pub fn log(&self, level: Level, target: &'static str, message: impl AsRef<str>) {
        if level > self.max_level {
            return;
        }
        let record = Record {
            level,
            target,
            message: self.redactor.redact(message.as_ref()),
        };
        if self.stderr {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(err, "{}", record.format());
        }
        self.ring.push(record);
    }

    pub fn info(&self, target: &'static str, message: impl AsRef<str>) {
        self.log(Level::Info, target, message);
    }

    pub fn warn(&self, target: &'static str, message: impl AsRef<str>) {
        self.log(Level::Warn, target, message);
    }

    pub fn error(&self, target: &'static str, message: impl AsRef<str>) {
        self.log(Level::Error, target, message);
    }

    pub fn snapshot(&self) -> Vec<Record> {
        self.ring.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_secret_shapes() {
        let r = Redactor::new(true);
        let out = r.redact("using key sk-live-abcdef123456 for request");
        assert!(!out.contains("abcdef123456"), "{out}");
        assert!(out.contains("sk-[redacted]"));
        let out = r.redact("Authorization: Bearer abcdef0123456789.token");
        assert!(!out.contains("abcdef0123456789"), "{out}");
        let out = r.redact("password=hunter2hunter2 and api_key: ZZZZsecret");
        assert!(!out.contains("hunter2hunter2"), "{out}");
        assert!(!out.contains("ZZZZsecret"), "{out}");
        assert!(out.contains("[redacted]"));
    }

    #[test]
    fn redacts_email_local_parts() {
        let r = Redactor::new(true);
        let out = r.redact("contact jane.doe+test@example.com about the crash");
        assert_eq!(out, "contact ***@example.com about the crash");
    }

    #[test]
    fn redacts_user_profile_paths() {
        std::env::set_var("USERPROFILE", r"C:\Users\alice");
        let r = Redactor::new(true);
        let out = r.redact(r"failed to open C:\Users\alice\Documents\secret.txt");
        assert!(!out.contains("alice"), "{out}");
        assert!(out.contains("%USERPROFILE%"));
        assert!(out.contains("secret.txt"));
    }

    #[test]
    fn short_values_and_plain_text_are_untouched() {
        let r = Redactor::new(true);
        assert_eq!(
            r.redact("launcher opened in 41 ms"),
            "launcher opened in 41 ms"
        );
        assert_eq!(r.redact("password=abc"), "password=abc");
    }

    #[test]
    fn disabled_redaction_is_passthrough() {
        let r = Redactor::new(false);
        assert_eq!(r.redact("sk-live-abcdef123456"), "sk-live-abcdef123456");
    }

    #[test]
    fn ring_buffer_is_bounded_and_ordered() {
        let ring = RingSink::new(3);
        for i in 0..5 {
            ring.push(Record {
                level: Level::Info,
                target: "t",
                message: format!("m{i}"),
            });
        }
        let snap = ring.snapshot();
        assert_eq!(snap.len(), 3);
        assert_eq!(snap[0].message, "m2");
        assert_eq!(snap[2].message, "m4");
    }

    #[test]
    fn logger_respects_level_filter() {
        let logger = Logger::new(Level::Warn, true);
        logger.info("test", "hidden");
        logger.error("test", "shown");
        let snap = logger.snapshot();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].level, Level::Error);
    }
}
