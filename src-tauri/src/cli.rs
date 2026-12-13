//! The command line for agents and scripts: reads what the launcher knows and prints JSON (or a
//! report as Markdown). It never starts the game and never changes a build. The exe is a window
//! program, so pipe it to make the shell wait: `.\MistLauncher.exe --list | Out-String`.

use crate::store::{self, Fork, Library};
use crate::{hw, knowledge, mods, perf, runner, runtimes};
use serde_json::{json, Value};
use std::path::Path;
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};

const HELP: &str = "Mist Launcher command line (read-only)

  --list                      builds in the library
  --doctor [build]            problems found, with MIST-E codes and fixes
  --logs <build> [--lines N]  the end of the build's newest log (default 200)
  --report <build>            a Markdown report for an agent or an issue
  --errors                    every known error
  --mods <build>              its mods and whether they are on
  --perf <build>              frame rates of its runs
  --advice <build>            settings its own docs suggest for this PC
  --launch <build> --dry-run  what a start would run, and what would stop it
  --version, --help

<build> is an id or a name from --list. Names and profile paths are masked in logs and reports.
Guide for agents: AGENTS.md and skills/mist-troubleshooting/SKILL.md";

fn find<'a>(lib: &'a Library, key: &str) -> Result<&'a Fork, String> {
    lib.forks.iter().find(|f| f.id == key || f.name.eq_ignore_ascii_case(key)).ok_or_else(|| format!("no build called \"{key}\": see --list"))
}

fn last_exit(data: &Path, f: &Fork) -> Option<store::Session> {
    store::load_sessions(data).into_iter().filter(|s| s.fork_id == f.id).max_by_key(|s| s.start)
}

/// The known errors that fit a build's last run, and the log they were found in.
pub fn diagnose(data: &Path, f: &Fork) -> (Option<i32>, Vec<knowledge::Finding>, String) {
    let last = last_exit(data, f);
    let code = last.as_ref().filter(|s| !s.stopped).and_then(|s| s.exit_code);
    let log = knowledge::newest_log(f).map(|p| knowledge::tail(&p, 256 * 1024)).unwrap_or_default();
    let mut found = vec![];
    if let Err(e) = runner::preflight(f) {
        found = knowledge::diagnose(None, &e, "");
    }
    // A run that ended well has nothing to explain.
    if code.is_some_and(|c| c != 0) {
        let crashes = knowledge::crash_log(f, last.map(|s| s.start)).map(|c| c.1).unwrap_or_default();
        for x in knowledge::diagnose(code, &log, &crashes) {
            if !found.iter().any(|y| y.error.id == x.error.id) {
                found.push(x);
            }
        }
    }
    (code, found, log)
}

pub fn report(data: &Path, f: &Fork) -> String {
    let (code, found, log) = diagnose(data, f);
    knowledge::report(f, code, &found, &mods::enabled_names(f), &log)
}

fn doctor(data: &Path, f: &Fork) -> Value {
    let (code, found, _) = diagnose(data, f);
    json!({
        "id": f.id, "name": f.name, "family": f.family, "path": f.path,
        "canStart": runner::preflight(f).err().map_or(json!(true), |e| json!(e)),
        "missingRuntimeFiles": runtimes::missing(f),
        "lastExitCode": code,
        "findings": found,
    })
}

fn run(args: &[String], data: &Path) -> Result<String, String> {
    let lib = store::load(data);
    let arg = |i: usize| args.get(i).map(String::as_str).filter(|a| !a.starts_with("--"));
    let build = || find(&lib, arg(1).ok_or("name a build: see --list")?);
    let pretty = |v: Value| serde_json::to_string_pretty(&v).map_err(|e| e.to_string());
    match args[0].as_str() {
        "--help" | "-h" | "/?" => Ok(HELP.into()),
        "--version" => Ok(env!("CARGO_PKG_VERSION").into()),
        "--list" => pretty(json!(lib
            .forks
            .iter()
            .map(|f| json!({"id": f.id, "name": f.name, "family": f.family, "version": f.version, "path": f.path, "gameDir": f.game_dir, "dataDir": f.data_dir, "log": f.log_path,
                "modes": f.modes, "defaultMode": f.default_mode, "source": f.source, "pinned": f.pinned}))
            .collect::<Vec<_>>())),
        "--doctor" => match arg(1) {
            Some(b) => pretty(doctor(data, find(&lib, b)?)),
            None => pretty(json!({"hardware": hw::detect(), "builds": lib.forks.iter().map(|f| doctor(data, f)).collect::<Vec<_>>()})),
        },
        "--logs" => {
            let f = build()?;
            let n = args.iter().position(|a| a == "--lines").and_then(|i| args.get(i + 1)).and_then(|n| n.parse().ok()).unwrap_or(200usize);
            let p = knowledge::newest_log(f).ok_or("no log yet: the build has not been played")?;
            let t = knowledge::tail(&p, 4 << 20);
            let lines: Vec<&str> = t.lines().collect();
            Ok(knowledge::mask(&lines[lines.len().saturating_sub(n)..].join("\n")))
        }
        "--report" => Ok(report(data, build()?)),
        "--errors" => pretty(json!(knowledge::errors())),
        "--mods" => pretty(json!(mods::list(build()?, runner::outside_game(&lib)))),
        "--perf" => {
            let f = build()?;
            pretty(json!(perf::runs(data, &lib).into_iter().filter(|r| r.fork_id.as_deref() == Some(&f.id)).collect::<Vec<_>>()))
        }
        "--advice" => pretty(json!(knowledge::advice(build()?, hw::detect()))),
        "--launch" => {
            let f = build()?;
            if !args.iter().any(|a| a == "--dry-run") {
                return Err("only --launch <build> --dry-run: the player starts the game from the launcher".into());
            }
            let m = f.modes.iter().find(|m| m.id == f.default_mode).or(f.modes.first());
            pretty(json!({
                "id": f.id, "mode": m.map(|m| &m.id), "script": m.map(|m| Path::new(&f.path).join(&m.script)),
                "problem": runner::preflight(f).err().or_else(|| runner::outside_game(&lib)),
                "missingRuntimeFiles": runtimes::missing(f),
            }))
        }
        a => Err(format!("unknown option {a}\n\n{HELP}")),
    }
}

/// Runs a command-line request. None = no such request: open the window.
pub fn handle(args: &[String], data: &Path) -> Option<i32> {
    if args.is_empty() || args[0] == "--after-update" {
        return None;
    }
    // Typed in a terminal, not piped: write into that terminal.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    use std::io::Write;
    match run(args, data) {
        Ok(t) => {
            let _ = writeln!(std::io::stdout(), "{t}");
            Some(0)
        }
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "{e}");
            Some(1)
        }
    }
}
