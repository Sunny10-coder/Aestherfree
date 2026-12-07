//! `AETHER.exe` — the graphical entry point.
//!
//! This binary is a Windows-subsystem executable: double clicking it opens the
//! launcher directly, with no console window flashing behind it. `aether.exe` (the
//! console binary) remains the scripting and diagnostics entry point.
//!
//! Every failure path ends in a message a normal user can act on, because a GUI
//! process with no console has nowhere else to put an error.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

use aether_platform::LaunchOptions;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run(&args)
}

fn run(args: &[String]) -> ExitCode {
    // Uninstall cleanup: restore the desktop work area and drop the watchdog marker
    // before the files disappear. Silent by design — the uninstaller is not a debugger.
    if args.iter().any(|arg| arg == "--cleanup") {
        return match aether_platform::backend::cleanup() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                aether_platform::backend::report_fatal(&format!("AETHER cleanup failed: {error}"));
                ExitCode::from(4)
            }
        };
    }

    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        let text = "AETHER launcher\n\n\
             AETHER.exe                 open the launcher\n\
             AETHER.exe --startup       start in the notification area\n\
             AETHER.exe --software      force the software renderer\n\
             AETHER.exe --selftest-window 30 --report <path>\n\
                                        render 30 frames, write a JSON report, exit\n\
             AETHER.exe --cleanup       restore the desktop after uninstall\n";
        aether_platform::backend::report_info(text);
        return ExitCode::SUCCESS;
    }

    let options = LaunchOptions::from_args(args);
    if options.is_selftest() {
        let frames = options.selftest_frames.unwrap_or(30);
        return match aether_platform::backend::run_window_selftest(frames, options.report) {
            Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
            Err(error) => {
                aether_platform::backend::report_fatal(&format!(
                    "AETHER could not run the window self-test.\n\n{error}"
                ));
                ExitCode::from(3)
            }
        };
    }

    match aether_platform::backend::run_launcher_with(options) {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(error) => {
            aether_platform::backend::report_fatal(&format!(
                "AETHER could not open the launcher.\n\n{error}\n\n\
                 Try the software renderer:\n\n    AETHER.exe --software"
            ));
            ExitCode::from(3)
        }
    }
}
