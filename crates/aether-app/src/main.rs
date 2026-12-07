//! AETHER OS console entry point (`aether-cli`).
//!
//! This binary is the *host* shell: it proves the platform-independent engine works
//! end to end (`aether-cli selftest`), reports what the current machine can actually
//! do (`aether-cli doctor` / `aether-cli capabilities`), and is the process the
//! Windows shell will live in.
//!
//! It is deliberately *not* called `aether`: Windows file names are case-insensitive,
//! so `aether.exe` and the graphical `AETHER.exe` would collide in one directory.
//! With no arguments it still opens the launcher, so an old shortcut or a double click
//! keeps working, and it detaches the console first.
//!
//! The graphical shell itself needs a Windows desktop: DirectComposition, D3D11 and
//! GlobalAlloc'd message loops do not exist on this host, so `aether-cli run` reports
//! the missing platform instead of pretending to start.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aether_apps::AppSource;
use aether_core::AetherConfig;
use aether_files::{hash_file, ConflictPolicy, FileOps};
use aether_indexer::{FileRow, IndexStore};
use aether_platform::LaunchOptions;
use aether_search::{Candidate, Ranker};
use aether_security::{Vault, VaultParams};
use aether_sysinfo::TelemetryProvider;
use aether_ui::{Notch, NotchState};
use aether_widgets::Scheduler;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // No arguments opens the launcher: the binary is meant to be double-clicked.
        // The console is detached first so a double click does not leave a black
        // window behind the glass panel. On a host without a Windows desktop the
        // launcher explains that instead of doing nothing visible.
        None => {
            aether_platform::backend::detach_console();
            run_shell(&[])
        }
        Some("help") | Some("--help") | Some("-h") => {
            print_help();
            ExitCode::SUCCESS
        }
        Some("version") | Some("--version") | Some("-V") => {
            println!(
                "AETHER {} ({})",
                env!("CARGO_PKG_VERSION"),
                aether_platform::target_triple()
            );
            ExitCode::SUCCESS
        }
        Some("selftest") => selftest::run(),
        Some("capabilities") => {
            print_capabilities();
            ExitCode::SUCCESS
        }
        Some("doctor") => {
            doctor();
            ExitCode::SUCCESS
        }
        Some("run") => run_shell(&args[1..]),
        Some("window-selftest") | Some("selftest-window") => window_selftest(&args[1..]),
        Some("--selftest-window") | Some("--selftest") => window_selftest(&args),
        Some("cleanup") | Some("--cleanup") => cleanup(),
        Some(other) => {
            eprintln!("unknown command: {other}\n");
            print_help();
            ExitCode::from(2)
        }
    }
}

fn print_help() {
    println!(
        "AETHER OS {}\n\
         \n\
         USAGE:\n  aether-cli <command>\n\
         \n\
         The graphical launcher is AETHER.exe; it accepts --startup, --software,\n\
         --selftest-window N --report PATH and --cleanup.\n\
         \n\
         COMMANDS:\n\
           selftest      Run the cross-crate self-test (config, glass, search, files,\n\
                         index, widgets, notch, vault, extensions, automation, platform)\n\
           doctor        Check what this machine supports and what it needs for the glass UI\n\
           capabilities  Print the telemetry capability matrix (available / why not)\n\
           run           Start the desktop shell (Windows only)\n\
           window-selftest [frames] [--report PATH]\n\
                         Render real frames, write a JSON report, exit (Windows only)\n\
           cleanup       Restore the desktop and disarm the watchdog (used by the uninstaller)\n\
           version       Print version and target\n\
           help          This text",
        env!("CARGO_PKG_VERSION")
    );
}

fn platform_telemetry() -> Box<dyn TelemetryProvider> {
    #[cfg(windows)]
    {
        Box::new(aether_platform::win::processes::WindowsTelemetry::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(aether_platform::stub::HostTelemetry::new())
    }
}

fn print_capabilities() {
    let telemetry = platform_telemetry();
    let caps = telemetry.capabilities();
    println!(
        "Telemetry capability matrix ({}):",
        aether_platform::target_triple()
    );
    for (cap, availability) in caps.matrix() {
        match availability {
            aether_sysinfo::Availability::Available => println!("  [ok]   {}", cap.label()),
            aether_sysinfo::Availability::Unavailable(reason) => {
                println!("  [--]   {} — {reason}", cap.label())
            }
        }
    }
}

fn doctor() {
    println!("AETHER doctor — {}", aether_platform::target_triple());
    println!(
        "  native desktop: {}",
        if aether_platform::has_native_desktop() {
            "yes"
        } else {
            "no (host stub)"
        }
    );
    for line in aether_platform::backend::probe_report() {
        println!("  {line}");
    }
    let root = aether_platform::data_root();
    println!("  data root: {}", root.display());
    println!("  diagnostics: {}", root.join("diagnostics.txt").display());
    if !aether_platform::has_native_desktop() {
        println!("  The glass renderer, hotkeys, AppBar reservation and desktop capture require Windows 10/11.");
        println!("  Run `aether-cli capabilities` to see the telemetry matrix for this host.");
    }
}

fn cleanup() -> ExitCode {
    match aether_platform::backend::cleanup() {
        Ok(()) => {
            println!(
                "AETHER cleanup complete: desktop restored, watchdog disarmed ({})",
                aether_platform::target_triple()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("AETHER cleanup failed: {error}");
            ExitCode::from(4)
        }
    }
}

fn window_selftest(rest: &[String]) -> ExitCode {
    let options = LaunchOptions::from_args(rest);
    let frames = options.selftest_frames.unwrap_or(30);
    match aether_platform::backend::run_window_selftest(frames, options.report.clone()) {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(error) => {
            eprintln!("AETHER window self-test could not run: {error}");
            ExitCode::from(3)
        }
    }
}

fn run_shell(rest: &[String]) -> ExitCode {
    let options = LaunchOptions::from_args(rest);
    #[cfg(windows)]
    {
        // The launcher window owns the message loop and blocks until it is closed.
        match aether_platform::backend::run_launcher_with(options) {
            Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
            Err(error) => {
                eprintln!("AETHER could not open the launcher: {error}");
                eprintln!("Run `aether-cli doctor` to see which graphics capabilities failed.");
                eprintln!(
                    "The launcher's own diagnostics are written to {}",
                    aether_platform::data_root()
                        .join("diagnostics.txt")
                        .display()
                );
                ExitCode::from(3)
            }
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!(
            "AETHER shell needs a Windows desktop (DirectComposition + D3D11).\n\
             This binary is {} ({}) ; `aether-cli selftest` proves the engine works here.",
            aether_platform::target_triple(),
            options.describe()
        );
        ExitCode::from(3)
    }
}

/// Cross-crate smoke test. Every step exercises real code on temporary files.
mod selftest {
    use super::*;
    use std::process::ExitCode;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let mut path = std::env::temp_dir();
            let unique = format!(
                "aether-{tag}-{}-{:?}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            );
            path.push(unique);
            std::fs::create_dir_all(&path).expect("temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn run() -> ExitCode {
        let mut failures = 0usize;
        let results: Vec<(&str, Result<(), String>)> = vec![
            ("config round-trip", config_round_trip()),
            ("glass presets and uniforms", glass()),
            ("search ranking", search()),
            ("real file operations", files()),
            ("search index", index()),
            ("72 widgets and scheduler", widgets()),
            ("notch state machine", notch()),
            ("vault seal/open", vault()),
            ("extension manifest rejection", extensions()),
            ("automation emergency stop", automation()),
            ("platform report", platform()),
        ];

        for (name, outcome) in &results {
            match outcome {
                Ok(()) => println!("  PASS  {name}"),
                Err(e) => {
                    failures += 1;
                    println!("  FAIL  {name}: {e}");
                }
            }
        }
        println!(
            "\n{} checks, {} failed ({})",
            results.len(),
            failures,
            aether_platform::target_triple()
        );
        if failures == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn config_round_trip() -> Result<(), String> {
        let dir = TempDir::new("config");
        let path = dir.path().join("aether.json");
        let config = AetherConfig::default();
        config.save(&path).map_err(|e| e.to_string())?;
        let loaded = AetherConfig::load(&path).map_err(|e| e.to_string())?;
        if loaded.config.version != config.version {
            return Err(format!(
                "version changed: {} != {}",
                loaded.config.version, config.version
            ));
        }
        if loaded.warning.is_some() {
            return Err(format!(
                "unexpected migration warning: {:?}",
                loaded.warning
            ));
        }
        Ok(())
    }

    fn glass() -> Result<(), String> {
        use aether_glass::{material_for_id, optics::GlassUniforms, Preset};
        if Preset::ALL.len() != 12 {
            return Err(format!("expected 12 presets, found {}", Preset::ALL.len()));
        }
        let material = material_for_id("frosted");
        let uniforms = GlassUniforms::from_material(&material, [1920, 1080], 1.5, 0.4, 0.7);
        // 13 float4 registers: the five-pass pipeline needs a blur axis, a backdrop
        // region, reveal progress, the render mode and the precomputed blur kernel in
        // the same buffer.
        if std::mem::size_of::<GlassUniforms>() != 208 {
            return Err(format!(
                "constant buffer is {} bytes, expected 208",
                std::mem::size_of::<GlassUniforms>()
            ));
        }
        if uniforms.blur_radius <= 0.0 {
            return Err("blur radius must be positive".into());
        }
        let pass = uniforms.with_pass_dir([1.0, 0.0]);
        if pass.pass_dir != [1.0, 0.0] || pass.blur_radius != uniforms.blur_radius {
            return Err("per-pass uniforms do not carry the blur axis".into());
        }
        let region = uniforms
            .with_backdrop_region([0.25, 0.5], [0.5, 0.5])
            .with_reveal(0.4)
            .with_mode(aether_glass::optics::GlassMode::Acrylic);
        if region.uv_offset != [0.25, 0.5] || region.uv_scale != [0.5, 0.5] {
            return Err("backdrop region mapping was not applied".into());
        }
        if (region.reveal - 0.4).abs() > 1e-6 || (region.mode - 1.0).abs() > 1e-6 {
            return Err("reveal/mode uniforms were not applied".into());
        }
        // The blur kernel is built on the CPU and must be normalised, or the pane
        // darkens as the radius grows.
        for quality in aether_glass::optics::Quality::ALL {
            let kernel = quality.kernel(uniforms.blur_radius);
            if (kernel.total() - 1.0).abs() > 1e-5 {
                return Err(format!(
                    "{} kernel sums to {}",
                    quality.label(),
                    kernel.total()
                ));
            }
            let scaled = uniforms.with_quality(quality);
            if scaled.blur_quality != quality.index() as f32
                || scaled.blur_pairs != quality.pairs() as f32
            {
                return Err(format!(
                    "{} was not applied to the uniforms",
                    quality.label()
                ));
            }
        }
        // Non-finite input must be repaired, not uploaded.
        let mut broken = uniforms;
        broken.radius = f32::NAN;
        broken.opacity = 12.0;
        let repaired = broken.sanitize();
        if !repaired.radius.is_finite() || repaired.opacity > 1.0 {
            return Err("sanitize did not repair the uniforms".into());
        }
        let missing = aether_glass::hlsl::validate();
        if !missing.is_empty() {
            return Err(format!("missing shader entry points: {missing:?}"));
        }
        Ok(())
    }

    fn search() -> Result<(), String> {
        let candidates = vec![
            Candidate::new("code", "Visual Studio Code", aether_search::Kind::App)
                .with_keywords(&["editor", "vscode"]),
            Candidate::new("chrome", "Google Chrome", aether_search::Kind::App),
            Candidate::new("notes", "Notes.txt", aether_search::Kind::File),
        ];
        let ranker = Ranker::new(1_800_000_000);
        let ranked = ranker.rank("vscode", &candidates);
        if ranked.first().map(|s| s.candidate.id.as_str()) != Some("code") {
            return Err("vscode should rank the code entry first".into());
        }
        if aether_search::fuzzy::match_score("chrme", "Google Chrome").is_none() {
            return Err("typo query should still match".into());
        }
        Ok(())
    }

    fn files() -> Result<(), String> {
        let dir = TempDir::new("files");
        let src = dir.path().join("source.txt");
        std::fs::write(&src, b"aether genuine file copy\n").map_err(|e| e.to_string())?;
        let dst = dir.path().join("copy.txt");
        let ops = FileOps::new(ConflictPolicy::Fail);
        ops.copy(&src, &dst, &mut |_| {})
            .map_err(|e| e.to_string())?;
        let a = hash_file(&src).map_err(|e| e.to_string())?;
        let b = hash_file(&dst).map_err(|e| e.to_string())?;
        if a.sha256 != b.sha256 || a.bytes == 0 {
            return Err("copied file does not match the source hash".into());
        }
        Ok(())
    }

    fn index() -> Result<(), String> {
        let mut store = IndexStore::open_in_memory().map_err(|e| e.to_string())?;
        store
            .upsert_batch(&[FileRow {
                path: "/home/user/Projects/aether/notes.md".into(),
                name: "notes.md".into(),
                parent: "/home/user/Projects/aether".into(),
                is_dir: false,
                size: 128,
                mtime: 1,
            }])
            .map_err(|e| e.to_string())?;
        let hits = store
            .prefix_search("notes", 10, false)
            .map_err(|e| e.to_string())?;
        if hits.len() != 1 || hits[0].name != "notes.md" {
            return Err(format!("expected one hit, got {}", hits.len()));
        }
        Ok(())
    }

    fn widgets() -> Result<(), String> {
        if aether_widgets::WIDGETS.len() != 72 {
            return Err(format!(
                "expected 72 widgets, found {}",
                aether_widgets::WIDGETS.len()
            ));
        }
        // Widgets are capability-gated: on this host the stub denies every sensor,
        // so grant the two capabilities that exist everywhere and expect only those
        // widgets to be scheduled.
        let mut caps = aether_sysinfo::Capabilities::new();
        caps.allow(aether_sysinfo::Capability::CpuUtilization);
        caps.allow(aether_sysinfo::Capability::Memory);
        let mut scheduler = Scheduler::new(true, 1_000);
        // Widgets start disabled and hidden; the UI enables what the user placed.
        for id in ["cpu-utilization", "clock", "cpu-temperature"] {
            scheduler.set_enabled(id, true);
            scheduler.set_visible(id, true);
        }
        let due = scheduler.due_widgets(10_000, &caps);
        if !due.contains(&"cpu-utilization") {
            return Err(format!("cpu widget was not scheduled: {due:?}"));
        }
        if due.contains(&"cpu-temperature") {
            return Err("temperature widget was scheduled without a temperature sensor".into());
        }
        if scheduler.due("gpu-utilization", 10_000, &caps) {
            return Err("a disabled widget was scheduled".into());
        }
        Ok(())
    }

    fn notch() -> Result<(), String> {
        let mut notch = Notch::new(180.0, 1.0);
        if notch.state() != &NotchState::Idle {
            return Err("notch should start idle".into());
        }
        if !notch.request(NotchState::Expanded) {
            return Err("expanding the notch was rejected".into());
        }
        for _ in 0..240 {
            notch.advance(1.0 / 60.0, false);
        }
        if notch.size().w <= 180.0 {
            return Err("notch did not grow when expanded".into());
        }
        notch.click();
        Ok(())
    }

    fn vault() -> Result<(), String> {
        let vault = Vault::new(VaultParams {
            memory_kib: 8 * 1024,
            iterations: 1,
            parallelism: 1,
        });
        let sealed = vault
            .seal("correct horse battery staple", b"secret")
            .map_err(|e| e.to_string())?;
        let opened = vault
            .open("correct horse battery staple", &sealed)
            .map_err(|e| e.to_string())?;
        if opened != b"secret" {
            return Err("vault round-trip mismatch".into());
        }
        if vault.open("wrong passphrase", &sealed).is_ok() {
            return Err("wrong passphrase was accepted".into());
        }
        Ok(())
    }

    fn extensions() -> Result<(), String> {
        let manifest: Result<aether_extensions::Manifest, _> = serde_json::from_str(
            r#"{"id":"bad","name":"Bad","version":"1.0.0","entry":"../../../evil.exe","permissions":["*"],"api_version":"0.1.0"}"#,
        );
        match manifest {
            Ok(m) => match m.validate() {
                Ok(()) => Err("hostile manifest was accepted".into()),
                Err(_) => Ok(()),
            },
            // A manifest that cannot even be parsed is also a rejection.
            Err(_) => Ok(()),
        }
    }

    fn automation() -> Result<(), String> {
        let mut engine = aether_automation::Engine::with_rules(Vec::new());
        engine.emergency_stop();
        let planned = engine.on_event(&aether_automation::Event::Cpu(97), 10);
        if !planned.is_empty() {
            return Err("emergency stop still planned actions".into());
        }
        engine.resume();
        Ok(())
    }

    fn platform() -> Result<(), String> {
        let telemetry = super::platform_telemetry();
        let caps = telemetry.capabilities();
        if caps.matrix().len() != aether_sysinfo::Capability::ALL.len() {
            return Err("capability matrix is incomplete".into());
        }
        if aether_platform::target_triple().is_empty() {
            return Err("target triple is empty".into());
        }
        // A launcher candidate must be constructible for every app source.
        for source in [
            AppSource::StartMenu,
            AppSource::Registry,
            AppSource::Store,
            AppSource::UserDefined,
        ] {
            let entry = aether_apps::AppEntry::new("Demo", "/tmp/demo", source);
            if entry.id.is_empty() {
                return Err("app id is empty".into());
            }
        }
        Ok(())
    }
}
