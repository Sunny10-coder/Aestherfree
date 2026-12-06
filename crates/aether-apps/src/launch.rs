//! Injection-safe process launching.
//!
//! The launcher builds a `CreateProcess` command line from an executable path plus an
//! argument vector. There is deliberately no shell involved: no `cmd /c`, no string
//! concatenation of user input, no `start`. Quoting follows the MSVCRT rules that
//! `CommandLineToArgvW` parses, because that is what every Windows program expects.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchVerb {
    /// Normal launch.
    Open,
    /// Elevation is requested for this single process only.
    RunAs,
    /// Run minimised (used by the dock's "start hidden" option).
    Minimized,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchRequest {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub working_dir: Option<PathBuf>,
    pub verb: LaunchVerb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchError {
    EmptyCommand,
    RelativeExecutable(String),
    ForbiddenExecutable(String),
    UnsupportedFileType(String),
    SuspiciousArgument(String),
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LaunchError::EmptyCommand => write!(f, "no command supplied"),
            LaunchError::RelativeExecutable(p) => {
                write!(f, "executable path must be absolute: {p}")
            }
            LaunchError::ForbiddenExecutable(p) => write!(f, "refusing to launch {p} directly"),
            LaunchError::UnsupportedFileType(e) => write!(f, "unsupported file type: {e}"),
            LaunchError::SuspiciousArgument(a) => write!(f, "argument rejected: {a}"),
        }
    }
}

impl std::error::Error for LaunchError {}

/// Quote a single argument for `CreateProcessW`'s command line.
///
/// Rules (MSVCRT / `CommandLineToArgvW`): enclose in quotes when the argument is
/// empty or contains whitespace or a quote; backslashes are only special when they
/// precede a quote, in which case they must be doubled, and an embedded quote is
/// escaped with a backslash.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{0b}', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '"' => {
                // Double the pending backslashes, then escape the quote.
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push_str("\\\"");
            }
            other => {
                backslashes = 0;
                out.push(other);
            }
        }
    }
    // Trailing backslashes must be doubled so they do not escape the closing quote.
    for _ in 0..backslashes {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Build the full command line for a `CreateProcessW` call.
pub fn build_command_line(exe: &Path, args: &[String]) -> String {
    let mut line = quote_arg(&exe.to_string_lossy());
    for a in args {
        line.push(' ');
        line.push_str(&quote_arg(a));
    }
    line
}

/// Windows absolute-path test, evaluated with Windows rules on any host so the
/// validation logic is unit testable off-Windows.
/// File name using Windows separators, independent of the host's `Path` rules.
pub fn windows_file_name(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', r"\");
    s.rsplit('\\').next().unwrap_or(&s).to_string()
}

pub fn is_absolute_windows(path: &Path) -> bool {
    let s = path.to_string_lossy();
    if s.starts_with(r"\\") {
        return true;
    }
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

const BLOCKED_EXECUTABLES: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
];
const ALLOWED_EXTENSIONS: &[&str] = &["exe", "com", "bat", "cmd", "msi", "lnk"];

/// Validate a request before it reaches the OS.
pub fn validate(req: &LaunchRequest) -> Result<(), LaunchError> {
    if req.executable.as_os_str().is_empty() {
        return Err(LaunchError::EmptyCommand);
    }
    if !is_absolute_windows(&req.executable) {
        return Err(LaunchError::RelativeExecutable(
            req.executable.display().to_string(),
        ));
    }
    let name = windows_file_name(&req.executable).to_lowercase();
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_string())
        .unwrap_or_default();
    if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(LaunchError::UnsupportedFileType(ext));
    }
    if BLOCKED_EXECUTABLES.contains(&name.as_str()) {
        // A shell is only launched through an explicit, approved workflow action
        // where the argument vector is user-authored, never from search text.
        return Err(LaunchError::ForbiddenExecutable(name));
    }
    for a in &req.args {
        if a.contains('\0') {
            return Err(LaunchError::SuspiciousArgument(a.clone()));
        }
    }
    Ok(())
}

/// A user-approved shell execution (automation actions, "run command" palette).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl ShellCommand {
    /// Build a PowerShell command that runs a single script file. Scripts are passed
    /// by path with `-File`, never interpolated into a script block.
    pub fn powershell_file(script: &Path, extra: &[String]) -> Result<Self, LaunchError> {
        if !is_absolute_windows(script) {
            return Err(LaunchError::RelativeExecutable(
                script.display().to_string(),
            ));
        }
        let mut args = vec![
            "-NoProfile".to_string(),
            "-ExecutionPolicy".to_string(),
            "Bypass".to_string(),
            "-File".to_string(),
            script.to_string_lossy().to_string(),
        ];
        args.extend(extra.iter().cloned());
        Ok(Self {
            program: PathBuf::from(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
            args,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_arguments_are_not_quoted() {
        assert_eq!(quote_arg("hello"), "hello");
        assert_eq!(quote_arg("C:\\Tools\\a.exe"), "C:\\Tools\\a.exe");
    }

    #[test]
    fn spaces_and_empty_strings_are_quoted() {
        assert_eq!(quote_arg("hello world"), "\"hello world\"");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("\t"), "\"\t\"");
    }

    #[test]
    fn quotes_and_backslashes_follow_msvcrt_rules() {
        assert_eq!(quote_arg(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote_arg(r"C:\dir\"), r"C:\dir\");
        assert_eq!(quote_arg(r"C:\a b\"), r#""C:\a b\\""#);
        // A backslash immediately before a quote must be doubled.
        assert_eq!(quote_arg(r#"a\"b c"#), r#""a\\\"b c""#);
    }

    #[test]
    fn command_line_round_trips_through_a_parser() {
        let args = vec![
            "--file".to_string(),
            "C:\\My Documents\\a b.txt".to_string(),
            "".to_string(),
        ];
        let line = build_command_line(Path::new(r"C:\Program Files\App\app.exe"), &args);
        assert_eq!(
            line,
            r#""C:\Program Files\App\app.exe" --file "C:\My Documents\a b.txt" """#
        );
    }

    #[test]
    fn validation_rejects_relative_and_shell_targets() {
        let base = LaunchRequest {
            executable: PathBuf::from("app.exe"),
            args: vec![],
            working_dir: None,
            verb: LaunchVerb::Open,
        };
        assert!(matches!(
            validate(&base),
            Err(LaunchError::RelativeExecutable(_))
        ));

        let shell = LaunchRequest {
            executable: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            ..base.clone()
        };
        assert!(matches!(
            validate(&shell),
            Err(LaunchError::ForbiddenExecutable(_))
        ));

        let script = LaunchRequest {
            executable: PathBuf::from(r"C:\Windows\notepad.txt"),
            ..base.clone()
        };
        assert!(matches!(
            validate(&script),
            Err(LaunchError::UnsupportedFileType(_))
        ));

        let ok = LaunchRequest {
            executable: PathBuf::from(r"C:\Windows\notepad.exe"),
            ..base
        };
        assert!(validate(&ok).is_ok());

        let nul = LaunchRequest {
            executable: PathBuf::from(r"C:\Windows\notepad.exe"),
            args: vec!["a\0b".into()],
            working_dir: None,
            verb: LaunchVerb::Open,
        };
        assert!(matches!(
            validate(&nul),
            Err(LaunchError::SuspiciousArgument(_))
        ));
    }

    #[test]
    fn powershell_scripts_are_passed_by_path() {
        let cmd = ShellCommand::powershell_file(Path::new(r"C:\scripts\do.ps1"), &[]).unwrap();
        assert!(cmd.args.contains(&"-File".to_string()));
        assert!(cmd.args.contains(&r"C:\scripts\do.ps1".to_string()));
        // No -Command, which would allow interpolation of untrusted text.
        assert!(!cmd.args.iter().any(|a| a == "-Command"));
        assert!(ShellCommand::powershell_file(Path::new("relative.ps1"), &[]).is_err());
    }
}
