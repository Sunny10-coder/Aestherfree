//! Launching what the user selected.
//!
//! The launcher hands the selected target to the Windows shell with
//! `ShellExecuteW`, exactly like Explorer's "Open" verb: `.lnk` shortcuts resolve to
//! their real target with the shortcut's own arguments and working directory, a
//! document opens in its registered application, and a directory opens in Explorer.
//! Nothing is concatenated into a command line for `cmd.exe`, so a file named
//! `notes & del *.txt.txt` cannot become a command.

use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// `ShellExecuteW` returns a pseudo-HINSTANCE; values above 32 mean success.
const SHELL_SUCCESS_FLOOR: isize = 32;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Join arguments using the MSVCRT quoting rules, so an argument with spaces stays
/// one argument after the target application parses it.
fn join_args(args: &[String]) -> String {
    let mut out = String::new();
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        out.push_str(&aether_apps::quote_arg(arg));
    }
    out
}

/// Open a path with the shell's default verb.
pub fn open(hwnd: HWND, path: &Path, args: &[String]) -> Result<(), String> {
    let file = wide(&path.to_string_lossy());
    let parameters = if args.is_empty() {
        None
    } else {
        Some(wide(&join_args(args)))
    };
    let operation = wide("open");
    let directory = if path.is_dir() {
        None
    } else {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| wide(&p.to_string_lossy()))
    };

    let result = unsafe {
        ShellExecuteW(
            hwnd,
            PCWSTR(operation.as_ptr()),
            PCWSTR(file.as_ptr()),
            parameters
                .as_ref()
                .map(|p| PCWSTR(p.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            directory
                .as_ref()
                .map(|d| PCWSTR(d.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            SW_SHOWNORMAL,
        )
    };

    let code = result.0 as isize;
    if code > SHELL_SUCCESS_FLOOR {
        Ok(())
    } else {
        Err(format!(
            "the shell could not open {} (ShellExecute code {code})",
            path.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::join_args;

    #[test]
    fn arguments_survive_spaces_and_quotes() {
        let args = vec![
            "--profile".to_string(),
            "C:\\Users\\me\\My Files".to_string(),
            "say \"hi\"".to_string(),
        ];
        assert_eq!(
            join_args(&args),
            "--profile \"C:\\Users\\me\\My Files\" \"say \\\"hi\\\"\""
        );
        assert_eq!(join_args(&[]), "");
    }
}
