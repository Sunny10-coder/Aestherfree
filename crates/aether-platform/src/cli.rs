//! Command-line surface shared by both binaries and every host.
//!
//! `AETHER.exe` is the graphical entry point (a Windows-subsystem binary, so double
//! clicking it never flashes a console). It accepts a small, documented flag set;
//! parsing lives here so it is unit tested on any host and the Windows backend never
//! grows a second, drifting copy.

use std::path::PathBuf;

/// How the launcher should start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    /// Force the WARP software rasteriser instead of trying the GPU first.
    pub software: bool,
    /// Started by the Run key: live in the tray without stealing focus.
    pub startup_hidden: bool,
    /// Self-test mode: render this many frames, write a report, then exit.
    pub selftest_frames: Option<u32>,
    /// Where the self-test report goes (defaults to `%TEMP%\aether-selftest.json`).
    pub report: Option<PathBuf>,
}

impl LaunchOptions {
    pub fn from_args(args: &[String]) -> Self {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            match args[index].as_str() {
                "--software" | "--warp" => options.software = true,
                "--startup" | "--tray" => options.startup_hidden = true,
                "--selftest-window" | "--selftest" => {
                    let frames = args
                        .get(index + 1)
                        .and_then(|value| value.parse::<u32>().ok())
                        .unwrap_or(30);
                    options.selftest_frames = Some(frames.max(1));
                    index += 1;
                }
                "--report" => {
                    if let Some(path) = args.get(index + 1) {
                        options.report = Some(PathBuf::from(path));
                        index += 1;
                    }
                }
                _ => {}
            }
            index += 1;
        }
        options
    }

    /// Short description used in the diagnostics header.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.software {
            parts.push("software rendering forced".into());
        }
        if self.startup_hidden {
            parts.push("started hidden".into());
        }
        match self.selftest_frames {
            Some(frames) => {
                parts.push(format!("self-test, {frames} frames"));
                parts.join(", ")
            }
            None if parts.is_empty() => "interactive".into(),
            None => parts.join(", "),
        }
    }

    /// True when the process should exit on its own after proving it rendered.
    pub fn is_selftest(&self) -> bool {
        self.selftest_frames.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_flags_is_an_interactive_launch() {
        let options = LaunchOptions::from_args(&[]);
        assert_eq!(options, LaunchOptions::default());
        assert!(!options.is_selftest());
        assert_eq!(options.describe(), "interactive");
    }

    #[test]
    fn software_and_startup_flags_are_recognised() {
        let options = LaunchOptions::from_args(&args(&["--software", "--tray"]));
        assert!(options.software && options.startup_hidden);
        assert!(options.describe().contains("software"));
        assert!(options.describe().contains("hidden"));
    }

    #[test]
    fn selftest_takes_a_frame_count_and_a_report_path() {
        let options = LaunchOptions::from_args(&args(&[
            "--selftest-window",
            "45",
            "--report",
            "C:\\Temp\\report.json",
        ]));
        assert_eq!(options.selftest_frames, Some(45));
        assert_eq!(
            options.report.as_deref(),
            Some(std::path::Path::new("C:\\Temp\\report.json"))
        );
        assert!(options.is_selftest());
        assert!(options.describe().contains("45 frames"));
    }

    #[test]
    fn a_missing_or_invalid_frame_count_falls_back_to_a_real_run() {
        // A bare `--selftest-window` still renders: it must never silently mean 0
        // frames and pass without drawing anything.
        let options = LaunchOptions::from_args(&args(&["--selftest-window"]));
        assert_eq!(options.selftest_frames, Some(30));
        let options = LaunchOptions::from_args(&args(&["--selftest-window", "not-a-number"]));
        assert_eq!(options.selftest_frames, Some(30));
        let options = LaunchOptions::from_args(&args(&["--selftest-window", "0"]));
        assert_eq!(options.selftest_frames, Some(1));
    }

    #[test]
    fn unknown_flags_are_ignored_rather_than_fatal() {
        let options = LaunchOptions::from_args(&args(&["--nonsense", "value"]));
        assert_eq!(options, LaunchOptions::default());
    }
}
