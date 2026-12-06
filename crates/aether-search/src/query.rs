//! Query parsing and provider routing.
//!
//! The launcher uses a single text field with sigil prefixes (Raycast-style) so
//! scope changes never cost a click. Parsing is intentionally forgiving: an unknown
//! sigil is part of the text, not an error.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Everything the enabled providers can offer.
    All,
    /// Windows Settings pages only.
    Settings,
    /// Shell/system commands only.
    Commands,
    /// File and folder index only.
    Files,
    /// Explicit web search.
    Web,
    /// Calculator / unit conversion.
    Calculator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedQuery {
    pub mode: Mode,
    pub text: String,
    /// True when the mode came from a sigil rather than a default.
    pub explicit: bool,
}

impl ParsedQuery {
    pub fn parse(input: &str) -> Self {
        let trimmed = input.trim_start();
        if let Some(rest) = trimmed.strip_prefix('>') {
            return Self {
                mode: Mode::Commands,
                text: rest.trim_start().to_string(),
                explicit: true,
            };
        }
        if let Some(rest) = trimmed.strip_prefix('?') {
            return Self {
                mode: Mode::Web,
                text: rest.trim_start().to_string(),
                explicit: true,
            };
        }
        if let Some(rest) = trimmed.strip_prefix('=') {
            return Self {
                mode: Mode::Calculator,
                text: rest.trim_start().to_string(),
                explicit: true,
            };
        }
        if let Some(rest) = trimmed.strip_prefix('/') {
            return Self {
                mode: Mode::Files,
                text: rest.trim_start().to_string(),
                explicit: true,
            };
        }
        if let Some(rest) = trimmed.strip_prefix('@') {
            return Self {
                mode: Mode::Settings,
                text: rest.trim_start().to_string(),
                explicit: true,
            };
        }
        // Bare path-like input is a file query even without a sigil.
        let looks_like_path = trimmed.contains(":\\")
            || trimmed.starts_with("\\\\")
            || trimmed.starts_with("~/")
            || trimmed.starts_with('%');
        Self {
            mode: if looks_like_path {
                Mode::Files
            } else {
                Mode::All
            },
            text: trimmed.to_string(),
            explicit: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigils_switch_mode() {
        assert_eq!(ParsedQuery::parse("> restart").mode, Mode::Commands);
        assert_eq!(ParsedQuery::parse("> restart").text, "restart");
        assert_eq!(ParsedQuery::parse("? rust ownership").mode, Mode::Web);
        assert_eq!(ParsedQuery::parse("= 2+2").mode, Mode::Calculator);
        assert_eq!(ParsedQuery::parse("/ etc").mode, Mode::Files);
        assert_eq!(ParsedQuery::parse("@ display").mode, Mode::Settings);
    }

    #[test]
    fn unknown_prefix_is_plain_text() {
        let q = ParsedQuery::parse("#notasigil");
        assert_eq!(q.mode, Mode::All);
        assert_eq!(q.text, "#notasigil");
        assert!(!q.explicit);
    }

    #[test]
    fn path_like_input_routes_to_files() {
        assert_eq!(ParsedQuery::parse(r"C:\Users\me").mode, Mode::Files);
        assert_eq!(ParsedQuery::parse(r"\\nas\share").mode, Mode::Files);
        assert_eq!(ParsedQuery::parse("~/Documents").mode, Mode::Files);
    }

    #[test]
    fn empty_query_is_flagged() {
        assert!(ParsedQuery::parse("").is_empty());
        assert!(ParsedQuery::parse("   ").is_empty());
        assert!(!ParsedQuery::parse("a").is_empty());
    }
}
