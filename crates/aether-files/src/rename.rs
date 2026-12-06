//! Batch renaming.
//!
//! Planning is pure: it validates every produced name with the same rules Windows
//! enforces and rejects collisions before anything touches the disk. Execution lives
//! in `ops`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::path::validate_file_name;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseMode {
    Keep,
    Lower,
    Upper,
    Title,
}

#[derive(Clone, Debug)]
pub struct BatchRenameSpec {
    /// Template with `{name}`, `{ext}`, `{n}`, `{counter:3}`, `{date}`, `{parent}`.
    pub pattern: String,
    pub start: u32,
    pub find: Option<String>,
    pub replace: String,
    pub case: CaseMode,
}

impl Default for BatchRenameSpec {
    fn default() -> Self {
        Self {
            pattern: "{name}".into(),
            start: 1,
            find: None,
            replace: String::new(),
            case: CaseMode::Keep,
        }
    }
}

impl BatchRenameSpec {
    /// `{find} -> {replace}` preset.
    pub fn find_replace(find: impl Into<String>, replace: impl Into<String>) -> Self {
        Self {
            find: Some(find.into()),
            replace: replace.into(),
            ..Default::default()
        }
    }

    /// Sequentially numbered preset: `photo {n}`.
    pub fn numbered(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamePair {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameError {
    Collision(PathBuf),
    InvalidName(String),
    EmptyPattern,
    UnknownToken(String),
}

impl std::fmt::Display for RenameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenameError::Collision(p) => write!(f, "two files would be renamed to {}", p.display()),
            RenameError::InvalidName(n) => write!(f, "invalid target name: {n}"),
            RenameError::EmptyPattern => write!(f, "rename pattern is empty"),
            RenameError::UnknownToken(t) => write!(f, "unknown rename token {{{t}}}"),
        }
    }
}

impl std::error::Error for RenameError {}

fn apply_case(s: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Keep => s.to_string(),
        CaseMode::Lower => s.to_lowercase(),
        CaseMode::Upper => s.to_uppercase(),
        CaseMode::Title => s
            .split(' ')
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase())
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn expand(
    spec: &str,
    stem: &str,
    ext: &str,
    index: u32,
    date: (i32, u32, u32),
    parent: &str,
) -> Result<String, RenameError> {
    let mut out = String::with_capacity(spec.len() + stem.len());
    let mut chars = spec.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        let mut token = String::new();
        for t in chars.by_ref() {
            if t == '}' {
                break;
            }
            token.push(t);
        }
        match token.as_str() {
            "name" => out.push_str(stem),
            "ext" => out.push_str(ext),
            "n" => out.push_str(&index.to_string()),
            "date" => out.push_str(&format!("{:04}-{:02}-{:02}", date.0, date.1, date.2)),
            "parent" => out.push_str(parent),
            other if other.starts_with("counter:") => {
                let width: usize = other["counter:".len()..]
                    .parse()
                    .map_err(|_| RenameError::UnknownToken(other.to_string()))?;
                out.push_str(&format!("{:0width$}", index, width = width));
            }
            other => return Err(RenameError::UnknownToken(other.to_string())),
        }
    }
    Ok(out)
}

/// Produce the list of renames without touching the filesystem.
pub fn plan(
    paths: &[PathBuf],
    spec: &BatchRenameSpec,
    date: (i32, u32, u32),
) -> Result<Vec<RenamePair>, RenameError> {
    if spec.pattern.trim().is_empty() && spec.find.is_none() {
        return Err(RenameError::EmptyPattern);
    }
    let pattern = if spec.pattern.trim().is_empty() {
        "{name}".to_string()
    } else {
        spec.pattern.clone()
    };
    let mut seen: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let mut out = Vec::with_capacity(paths.len());

    for (i, path) in paths.iter().enumerate() {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let parent = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();

        let mut base = stem;
        if let Some(find) = &spec.find {
            base = base.replace(find.as_str(), &spec.replace);
        }
        base = apply_case(&base, spec.case);

        let index = spec.start + i as u32;
        let mut name = expand(&pattern, &base, &ext, index, date, &parent)?;
        // Keep the source extension only when the pattern neither placed `{ext}`
        // nor chose an extension of its own: "scan {n}" -> "scan 001.txt", while
        // "{name}.bak" stays "a.bak".
        let pattern_has_ext = pattern.contains("{ext}") || Path::new(&name).extension().is_some();
        if !ext.is_empty() && !pattern_has_ext {
            name.push('.');
            name.push_str(&ext);
        }
        validate_file_name(&name).map_err(|_| RenameError::InvalidName(name.clone()))?;
        let target = path.parent().unwrap_or(Path::new("")).join(&name);

        if let Some(count) = seen.get(&target) {
            let _ = count;
            return Err(RenameError::Collision(target));
        }
        seen.insert(target.clone(), i);
        out.push(RenamePair {
            from: path.clone(),
            to: target,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn numbered_pattern_keeps_extension() {
        let paths = vec![p("C:/a/report.txt"), p("C:/a/notes.txt")];
        let spec = BatchRenameSpec::numbered("scan {counter:3}");
        let plan = plan(&paths, &spec, (2026, 12, 6)).unwrap();
        assert_eq!(plan[0].to, p("C:/a/scan 001.txt"));
        assert_eq!(plan[1].to, p("C:/a/scan 002.txt"));
    }

    #[test]
    fn find_replace_touches_stem_only() {
        let paths = vec![p("C:/a/IMG_001.jpg")];
        let spec = BatchRenameSpec::find_replace("IMG_", "Holiday-");
        let plan = plan(&paths, &spec, (2026, 12, 6)).unwrap();
        assert_eq!(plan[0].to, p("C:/a/Holiday-001.jpg"));
    }

    #[test]
    fn extra_extension_in_pattern_is_not_doubled() {
        let paths = vec![p("C:/a/a.txt")];
        let spec = BatchRenameSpec {
            pattern: "{name}.bak".into(),
            ..Default::default()
        };
        let plan = plan(&paths, &spec, (2026, 12, 6)).unwrap();
        assert_eq!(plan[0].to, p("C:/a/a.bak"));
    }

    #[test]
    fn collisions_are_reported_before_execution() {
        let paths = vec![p("C:/a/one.txt"), p("C:/a/two.txt")];
        let spec = BatchRenameSpec {
            pattern: "same".into(),
            ..Default::default()
        };
        assert!(matches!(
            plan(&paths, &spec, (2026, 1, 1)),
            Err(RenameError::Collision(_))
        ));
    }

    #[test]
    fn invalid_characters_are_rejected() {
        let paths = vec![p("C:/a/one.txt")];
        let spec = BatchRenameSpec {
            pattern: "bad:name".into(),
            ..Default::default()
        };
        assert!(matches!(
            plan(&paths, &spec, (2026, 1, 1)),
            Err(RenameError::InvalidName(_))
        ));
    }

    #[test]
    fn unknown_token_is_an_error() {
        let paths = vec![p("C:/a/one.txt")];
        let spec = BatchRenameSpec {
            pattern: "{bogus}".into(),
            ..Default::default()
        };
        assert!(matches!(
            plan(&paths, &spec, (2026, 1, 1)),
            Err(RenameError::UnknownToken(_))
        ));
    }

    #[test]
    fn case_modes_apply_to_the_stem() {
        let paths = vec![p("C:/a/hello world.txt")];
        for (mode, expect) in [
            (CaseMode::Upper, "HELLO WORLD.txt"),
            (CaseMode::Lower, "hello world.txt"),
            (CaseMode::Title, "Hello World.txt"),
        ] {
            let spec = BatchRenameSpec {
                case: mode,
                ..Default::default()
            };
            let plan = plan(&paths, &spec, (2026, 1, 1)).unwrap();
            assert_eq!(plan[0].to.file_name().unwrap().to_str().unwrap(), expect);
        }
    }

    #[test]
    fn empty_pattern_without_find_is_rejected() {
        let spec = BatchRenameSpec {
            pattern: "  ".into(),
            ..Default::default()
        };
        assert_eq!(
            plan(&[p("C:/a/x.txt")], &spec, (2026, 1, 1)),
            Err(RenameError::EmptyPattern)
        );
    }
}
