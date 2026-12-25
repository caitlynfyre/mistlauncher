//! Starts a fork with no console window, streams its output and its log file into the launcher,
//! and stops the whole process tree on request.
//!
//! The launch script runs inside a Windows job object: everything it starts (powershell, larp.exe,
//! the game) is in the job, so Stop ends all of it at once and "still running" means "anything in
//! the job is alive". The job does not kill on close: closing the launcher leaves the game running.

use crate::procs;
use crate::store::{self, Fork, Library, Session};
use crate::AppState;
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Runtime};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    QueryInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// UTF-16LE base64, as powershell's -EncodedCommand wants it.
fn ps_encode(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let b: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A powershell single-quoted string.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The console window's title: cmd's `start` would read quotes and & | ^ < > as syntax.
fn window_title(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '"' | '&' | '|' | '^' | '<' | '>' | '%')).collect()
}
const MAX_BATCH: usize = 400;
const HISTORY: usize = 5000;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunInfo {
    pub fork_id: String,
    pub mode: String,
    pub mode_label: String,
    pub started: i64,
}

pub struct Running {
    pub info: RunInfo,
    job: isize,
    pid: u32,
    dir: PathBuf,
    stop: Arc<AtomicBool>,
}

/// The run in progress, on disk: if the launcher is closed mid-game, the next start picks it up.
#[derive(Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    fork_id: String,
    mode: String,
    mode_label: String,
    started: i64,
}

fn marker_path(state: &AppState) -> PathBuf {
    state.data_dir.join("running.json")
}

#[derive(Serialize, Clone)]
pub struct Line {
    /// `launcher` (the script's own output) or `log` (the fork's log file) or `sys` (the launcher).
    pub src: &'static str,
    /// info | warn | error
    pub lvl: &'static str,
    pub text: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ConsoleEvent {
    fork_id: String,
    lines: Vec<Line>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunStateEvent {
    pub fork_id: String,
    pub running: bool,
    pub mode_label: String,
    pub started: i64,
    pub exit_code: Option<i32>,
    pub duration_secs: u64,
    pub stopped: bool,
}

pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                while let Some(&n) = it.peek() {
                    it.next();
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

fn level(text: &str) -> &'static str {
    let head: String = text.chars().take(64).collect::<String>().to_ascii_uppercase();
    if head.contains(" ERROR") || head.starts_with("ERROR") || head.contains("PANICKED") || text.contains("Exception") {
        "error"
    } else if head.contains(" WARN") || head.starts_with("WARN") {
        "warn"
    } else {
        "info"
    }
}

fn line(src: &'static str, raw: &str) -> Line {
    let text = strip_ansi(raw);
    Line { src, lvl: level(&text), text }
}

/// Collects lines from the readers and sends them to the window in batches (a few events a second,
/// not one per line: the log can write thousands of lines a minute).
/// Keeps the lines (so a window opened later, or again after tray mode, shows the whole run) and
/// sends them to the window if there is one.
pub fn publish<R: Runtime>(app: &AppHandle<R>, state: &AppState, fork_id: &str, lines: Vec<Line>) {
    {
        let mut all = state.console.lock().unwrap();
        let q = all.entry(fork_id.to_string()).or_default();
        q.extend(lines.iter().cloned());
        while q.len() > HISTORY {
            q.pop_front();
        }
    }
    let _ = app.emit("console", ConsoleEvent { fork_id: fork_id.to_string(), lines });
}

/// One launcher line in a fork's console (save sync, updates, checks).
pub fn say<R: Runtime>(app: &AppHandle<R>, state: &AppState, fork_id: &str, lvl: &'static str, text: impl Into<String>) {
    publish(app, state, fork_id, vec![Line { src: "sys", lvl, text: text.into() }]);
}

fn start_discord<R: Runtime>(app: &AppHandle<R>, state: &AppState, fork: &Fork) -> Option<crate::discord::Helper> {
    match crate::discord::start(&state.data_dir, fork) {
        Ok(h) => {
            if h.is_some() {
                say(app, state, &fork.id, "info", "Discord status: on until the game ends");
            }
            h
        }
        Err(e) => {
            say(app, state, &fork.id, "warn", format!("Discord status: off, {e}"));
            None
        }
    }
}

pub fn history(state: &AppState, fork_id: &str) -> Vec<Line> {
    state.console.lock().unwrap().get(fork_id).map(|q| q.iter().cloned().collect()).unwrap_or_default()
}

/// The end of the build's last log, for a build that hasn't run since the launcher started.
pub fn last_log(data: &Path, lib: &Library, fork_id: &str) -> Vec<Line> {
    let Some(f) = lib.forks.iter().find(|f| f.id == fork_id) else { return vec![] };
    // Builds that share a log folder: only the log's content tells whose it is.
    let shared = f.log_path.is_some() && lib.forks.iter().any(|o| o.id != f.id && o.log_path == f.log_path);
    let file = if shared {
        crate::perf::runs(data, lib).into_iter().find(|r| r.fork_id.as_deref() == Some(fork_id)).map(|r| PathBuf::from(r.file))
    } else {
        crate::knowledge::newest_log(f)
    };
    let Some(file) = file else { return vec![] };
    let text = crate::knowledge::tail(&file, 256 * 1024);
    if text.trim().is_empty() {
        return vec![];
    }
    let when = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format(", %d %b %Y %H:%M").to_string())
        .unwrap_or_default();
    let mut out = vec![Line { src: "sys", lvl: "info", text: format!("Last run{when}: {}", file.display()) }];
    let all: Vec<&str> = text.lines().collect();
    out.extend(all[all.len().saturating_sub(1400)..].iter().map(|l| line("log", l)));
    out
}

pub fn clear_history(state: &AppState, fork_id: &str) {
    state.console.lock().unwrap().remove(fork_id);
}

fn spawn_emitter<R: Runtime>(app: AppHandle<R>, state: Arc<AppState>, fork_id: String, rx: mpsc::Receiver<Line>) {
    thread::spawn(move || {
        let mut buf = Vec::with_capacity(64);
        loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(l) => {
                    buf.push(l);
                    if buf.len() < MAX_BATCH {
                        continue;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if !buf.is_empty() {
                        publish(&app, &state, &fork_id, std::mem::take(&mut buf));
                    }
                    break;
                }
            }
            if !buf.is_empty() {
                publish(&app, &state, &fork_id, std::mem::take(&mut buf));
            }
        }
    });
}

fn pipe_reader<R: Read + Send + 'static>(r: R, tx: mpsc::Sender<Line>) {
    thread::spawn(move || {
        let mut rd = BufReader::new(r);
        let mut bytes = Vec::new();
        while let Ok(n) = rd.read_until(b'\n', &mut bytes) {
            if n == 0 {
                break;
            }
            let s = String::from_utf8_lossy(&bytes);
            let s = s.trim_end_matches(['\n', '\r']);
            if !s.trim().is_empty() {
                let _ = tx.send(line("launcher", s));
            }
            bytes.clear();
        }
    });
}

/// The log written by this run: the file (if written since `since`) or the newest such file in a folder.
fn resolve_log(p: &Path, since: SystemTime) -> Option<PathBuf> {
    let fresh = |m: &fs::Metadata| m.modified().map(|t| t + Duration::from_secs(3) >= since).unwrap_or(false);
    if p.is_dir() {
        let entries: Vec<(fs::Metadata, PathBuf)> =
            fs::read_dir(p).ok()?.flatten().filter_map(|e| Some((e.metadata().ok()?, e.path()))).collect();
        let top = entries
            .iter()
            .filter(|(m, _)| m.is_file() && fresh(m))
            .max_by_key(|(m, _)| m.modified().ok())
            .map(|(_, p)| p.clone());
        if top.is_some() {
            return top;
        }
        // Doomsday: one folder per run (logs\<yyyyMMdd-HHmmss>\), the game's log in play-err.log,
        // its output in play.log. Follow the newest run folder made since the start. The compile
        // step (folder name ending in -compile) prints its progress ("pipelines compiled N of M")
        // to play.log, so that one is followed there.
        let run = entries
            .iter()
            .filter(|(m, _)| m.is_dir() && fresh(m))
            .max_by_key(|(m, _)| m.modified().ok())
            .map(|(_, p)| p.clone())?;
        let compile = run.file_name().is_some_and(|n| n.to_string_lossy().ends_with("-compile"));
        let order = if compile { ["play.log", "play-err.log"] } else { ["play-err.log", "play.log"] };
        order.iter().map(|n| run.join(n)).find(|f| f.is_file())
    } else {
        let m = fs::metadata(p).ok()?;
        fresh(&m).then(|| p.to_path_buf())
    }
}

/// Follows the fork's log file while the run lasts (polling: no file watcher thread pool needed).
fn spawn_tail(log: PathBuf, since: SystemTime, done: Arc<AtomicBool>, tx: mpsc::Sender<Line>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut file: Option<PathBuf> = None;
        let mut offset = 0u64;
        let mut partial = Vec::<u8>::new();
        let mut announced = false;
        loop {
            let finishing = done.load(Ordering::Acquire);
            if file.is_none() {
                file = resolve_log(&log, since);
            }
            if let Some(f) = &file {
                if !announced {
                    let _ = tx.send(Line { src: "sys", lvl: "info", text: format!("following {}", f.display()) });
                    announced = true;
                }
                if let Ok(mut h) = fs::File::open(f) {
                    let len = h.metadata().map(|m| m.len()).unwrap_or(0);
                    if len < offset {
                        offset = 0; // written anew
                        partial.clear();
                    }
                    if len > offset && h.seek(SeekFrom::Start(offset)).is_ok() {
                        let mut chunk = Vec::with_capacity((len - offset) as usize);
                        if let Ok(n) = (&mut h).take(len - offset).read_to_end(&mut chunk) {
                            offset += n as u64;
                            partial.extend_from_slice(&chunk);
                            while let Some(i) = partial.iter().position(|&b| b == b'\n') {
                                let rest = partial.split_off(i + 1);
                                let s = String::from_utf8_lossy(&partial).trim_end_matches(['\n', '\r']).to_string();
                                partial = rest;
                                if !s.trim().is_empty() {
                                    let _ = tx.send(line("log", &s));
                                }
                            }
                        }
                    }
                }
            }
            if finishing {
                if !partial.is_empty() {
                    let s = String::from_utf8_lossy(&partial).to_string();
                    let _ = tx.send(line("log", &s));
                }
                break;
            }
            thread::sleep(Duration::from_millis(300));
        }
    })
}

fn job_active(job: isize) -> u32 {
    let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        QueryInformationJobObject(
            job as HANDLE,
            JobObjectBasicAccountingInformation,
            &mut info as *mut _ as *mut _,
            std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 { 0 } else { info.ActiveProcesses }
}

/// larp-dilih: its own launcher (larp-launcher.exe) is a window with a Play button. Mist Launcher starts the
/// game itself, the way that Play does (binlaunch-dilih.ps1 asks larp-launcher.exe --print-env for the
/// arguments, variables and settings, so DILIH's defaults stay as shipped), and tracks the run, the log and
/// the playtime like any other fork. The script lives in the launcher's own sources and is put into the
/// fork's bin folder before each start, so a new DILIH version needs nothing done by hand.
pub const DILIH_SCRIPT: &str = include_str!("../scripts/launch-dilih.ps1");
pub const DILIH_SCRIPT_NAME: &str = "launch-dilih.ps1";

pub fn deploy_dilih(dir: &Path) -> Result<(), String> {
    let p = dir.join("bin").join(DILIH_SCRIPT_NAME);
    if fs::read_to_string(&p).is_ok_and(|t| t == DILIH_SCRIPT) {
        return Ok(());
    }
    fs::write(&p, DILIH_SCRIPT).map_err(|e| format!("could not write {}: {e}", p.display()))
}

/// VODKA: its own launcher (vodka-launcher.exe) is a window with a Play button. Mist Launcher starts vodka.exe
/// itself with what that Play sets (launch-vodka.ps1, beside vodka.exe: the LARP_* variables, the nvprofile
/// check, `run <game> --execute --console ...`), reading vodka-launcher's launcher-config.json when there is one.
/// The script and the two mode .cmd files are written when the build is added and before each start, so a new
/// VODKA release folder needs nothing done by hand but a game-dir.txt.
pub const VODKA_SCRIPT: &str = include_str!("../scripts/launch-vodka.ps1");
pub const VODKA_SCRIPT_NAME: &str = "launch-vodka.ps1";

/// A .cmd this launcher wrote, under this name or its earlier one (Fork Launcher).
fn ours(p: &Path, family: &str) -> bool {
    let t = fs::read_to_string(p).unwrap_or_default();
    t.contains(&format!("rem mist-launcher-{family}")) || t.contains(&format!("rem fork-launcher-{family}"))
}

pub fn deploy_vodka(dir: &Path) -> Result<(), String> {
    let write = |name: &str, text: &str| -> Result<(), String> {
        let p = dir.join(name);
        if fs::read_to_string(&p).is_ok_and(|t| t == text) {
            return Ok(());
        }
        fs::write(&p, text).map_err(|e| format!("could not write {}: {e}", p.display()))
    };
    write(VODKA_SCRIPT_NAME, VODKA_SCRIPT)?;
    for (name, extra) in [("series-s.cmd", " -SeriesS"), ("series-x.cmd", "")] {
        let p = dir.join(name);
        // A .cmd the user wrote is left alone; ours carries the marker line.
        if p.is_file() && !ours(&p, "vodka") {
            continue;
        }
        let text = format!(
            "@echo off\r\nrem mist-launcher-vodka: starts VODKA without vodka-launcher.exe (written by Mist Launcher)\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{VODKA_SCRIPT_NAME}\"{extra} %*\r\nif errorlevel 1 pause\r\n"
        );
        write(name, &text)?;
    }
    Ok(())
}

/// What would make the start fail a few seconds in, said before anything starts.
pub const CLANCY_SCRIPT: &str = include_str!("../scripts/launch-clancy.ps1");
pub fn deploy_clancy(dir: &Path) -> Result<(), String> {
    fs::write(dir.join("clancy-ultra-keys.json"), include_str!("../scripts/clancy-ultra-keys.json")).map_err(|e| e.to_string())?;
    fs::write(dir.join("launch-clancy.ps1"), CLANCY_SCRIPT).map_err(|e| e.to_string())?;
    for (name, extra) in [("configured.cmd", ""), ("series-s.cmd", " -SeriesS"), ("series-x.cmd", " -SeriesX")] {
        let p = dir.join(name);
        if p.is_file() && !ours(&p, "clancy") { continue; }
        fs::write(p, format!("@echo off\r\nrem mist-launcher-clancy\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0launch-clancy.ps1\"{extra} %*\r\nexit /b %errorlevel%\r\n")).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The start files of a build whose project starts it from its own launcher window.
/// The .cmd files work without Mist Launcher too.
pub fn deploy(family: &str, dir: &Path) -> Result<(), String> {
    match family {
        "vodka" => deploy_vodka(dir),
        "dilih" => deploy_dilih(dir),
        "clancy" => deploy_clancy(dir),
        _ => Ok(()),
    }
}

pub fn preflight(fork: &Fork) -> Result<(), String> {
    let dir = PathBuf::from(&fork.path);
    if !dir.is_dir() {
        return Err(format!("the build's folder {} is gone", dir.display()));
    }
    match fork.family.as_str() {
        "clancy" => {
            for file in ["bin/clancy.exe", "Clancy Launcher.exe", "bin/D3D12/D3D12Core.dll"] {
                if !dir.join(file).is_file() { return Err(format!("{file} is missing in {}", dir.display())); }
            }
            let g = crate::detect::detect(&fork.path).ok().and_then(|d| d.fork.game_dir).ok_or("Set game_dir in Clancy launch settings")?;
            if !Path::new(&g).join("game_scarlett_master.exe").is_file() { return Err(format!("no game_scarlett_master.exe in {g}")); }
            Ok(())
        }
        "larp" | "gimzzy" | "dilih" => {
            if !dir.join("bin").join("larp.exe").is_file() {
                return Err("bin\\larp.exe is missing".into());
            }
            // Read the game folder now (options.ini or game-dir.txt may have changed since adding).
            let fresh = crate::detect::detect(&fork.path).ok().and_then(|d| d.fork.game_dir);
            match fresh {
                Some(g) if Path::new(&g).join("game_scarlett_master.exe").is_file() => Ok(()),
                Some(g) => Err(format!("no game_scarlett_master.exe in {g}: set the game folder in Settings")),
                None => Err("no game folder set for this build: set it in Settings".into()),
            }
        }
        "vodka" => {
            if !dir.join("vodka.exe").is_file() {
                return Err("vodka.exe is missing".into());
            }
            if !dir.join("shader-replace").is_dir() {
                return Err("shader-replace is missing beside vodka.exe: extract the whole VODKA zip".into());
            }
            let fresh = crate::detect::detect(&fork.path).ok().and_then(|d| d.fork.game_dir);
            match fresh {
                Some(g) if Path::new(&g).join("game_scarlett_master.exe").is_file() => Ok(()),
                Some(g) => Err(format!("no game_scarlett_master.exe in {g}: set the game folder in Settings")),
                None => Err("no game folder set for this build (game-dir.txt): set it in Settings".into()),
            }
        }
        "darner" if !dir.join("target").join("release").join("darner.exe").is_file() => {
            Err("target\\release\\darner.exe is missing: build Darner first".into())
        }
        _ => Ok(()),
    }
}

pub fn launch<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork: &Fork, mode_id: &str) -> Result<RunInfo, String> {
    let mut run = state.run.lock().unwrap();
    if let Some(r) = run.as_ref() {
        return Err(format!("{} is already running: stop it first", r.info.fork_id));
    }
    if let Some(u) = state.updating.lock().unwrap().as_ref() {
        return Err(format!("{u} is being updated: wait for the build to finish"));
    }
    let mode = fork.modes.iter().find(|m| m.id == mode_id).ok_or("unknown launch mode")?.clone();
    let dir = PathBuf::from(&fork.path);
    let script = dir.join(&mode.script);
    let dilih = fork.family == "dilih";
    let clancy = fork.family == "clancy";
    let vodka = fork.family == "vodka";
    let larp_like = fork.family == "larp" || fork.family == "gimzzy" || dilih || vodka || clancy;
    preflight(fork)?;
    deploy(&fork.family, &dir)?;
    if !script.exists() {
        return Err(format!("{} is missing", script.display()));
    }
    let is_exe = mode.script.to_ascii_lowercase().ends_with(".exe");
    // larp-family .cmd files only call bin\launch.ps1 and then `pause`, which hides the game's exit
    // code: call the script the same way they do, so a crash shows as one.
    let ps1 = if clancy { dir.join("launch-clancy.ps1") } else if vodka { dir.join(VODKA_SCRIPT_NAME) } else { dir.join("bin").join(if dilih { DILIH_SCRIPT_NAME } else { "launch.ps1" }) };
    let cmd_text = if larp_like && !is_exe { fs::read_to_string(&script).unwrap_or_default() } else { String::new() };
    let direct = larp_like && ps1.is_file() && (cmd_text.contains("launch.ps1") || (vodka && cmd_text.contains(VODKA_SCRIPT_NAME)) || (clancy && cmd_text.contains("launch-clancy.ps1")));
    let window = state.lib.lock().unwrap().settings.console_window;
    // The game's own window stays open after a crash, so the code arrives through this file first.
    let exit_file = state.data_dir.join("exit-code.txt");
    let _ = fs::remove_file(&exit_file);
    let mut cmd = if window {
        // Its own console window, like double-clicking the .cmd. `start /wait` keeps everything
        // inside the job, so Stop and the exit code work the same; the log tail still feeds the
        // in-app console.
        let title = window_title(&format!("{} · {}", fork.name, mode.label));
        let inner = if is_exe {
            format!("\"{}\"", script.display())
        } else if direct {
            let mut call = format!("& {}", ps_quote(&ps1.to_string_lossy()));
            if cmd_text.contains("-SeriesS") {
                call.push_str(" -SeriesS");
            }
            if cmd_text.contains("-SeriesX") { call.push_str(" -SeriesX"); }
            if fork.intro {
                call.push_str(" -Intro");
            }
            // Like the .cmd's `pause`, but only when something went wrong, so a normal quit
            // doesn't hold the run open.
            let body = format!(
                "{call}; $c = $LASTEXITCODE; if ($c) {{ [IO.File]::WriteAllText({}, \"$c\"); Write-Host ''; Write-Host \"Exited with code $c.\" -ForegroundColor Red; Read-Host 'Press Enter to close' | Out-Null }}; exit $c",
                ps_quote(&exit_file.to_string_lossy())
            );
            format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -EncodedCommand {}", ps_encode(&body))
        } else {
            let extra = if larp_like && fork.intro { " -Intro" } else { "" };
            format!("cmd.exe /d /c \"\"{}\"{}\"", script.display(), extra)
        };
        let mut c = Command::new("cmd.exe");
        c.raw_arg(format!("/d /s /c \"start \"{title}\" /wait {inner}\""));
        c
    } else if is_exe {
        Command::new(&script)
    } else if direct {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&ps1);
        if cmd_text.contains("-SeriesS") {
            c.arg("-SeriesS");
        }
        if cmd_text.contains("-SeriesX") { c.arg("-SeriesX"); }
        if fork.intro {
            c.arg("-Intro");
        }
        c
    } else {
        let extra = if larp_like && fork.intro { " -Intro" } else { "" };
        let mut c = Command::new("cmd.exe");
        // /s: keep the quotes as written; `pause` at the end of the scripts reads the empty stdin and returns.
        c.raw_arg(format!("/d /s /c \"\"{}\"{}\"", script.display(), extra));
        c
    };
    cmd.current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let since = SystemTime::now();
    let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", script.display()))?;
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) } as isize;
    let in_job = job != 0 && unsafe { AssignProcessToJobObject(job as HANDLE, child.as_raw_handle() as HANDLE) } != 0;

    let (tx, rx) = mpsc::channel::<Line>();
    spawn_emitter(app.clone(), state.clone(), fork.id.clone(), rx);
    let _ = tx.send(Line { src: "sys", lvl: "info", text: format!("▶ {} · {} ({})", fork.name, mode.label, mode.script) });
    if !in_job {
        let _ = tx.send(Line { src: "sys", lvl: "warn", text: "could not group the processes: Stop falls back to taskkill".into() });
    }
    if let Some(o) = child.stdout.take() {
        pipe_reader(o, tx.clone());
    }
    if let Some(e) = child.stderr.take() {
        pipe_reader(e, tx.clone());
    }
    let done = Arc::new(AtomicBool::new(false));
    let tail = fork.log_path.as_ref().map(|p| spawn_tail(PathBuf::from(p), since, done.clone(), tx.clone()));

    let started = chrono::Utc::now().timestamp();
    let info = RunInfo { fork_id: fork.id.clone(), mode: mode.id.clone(), mode_label: mode.label.clone(), started };
    let stop = Arc::new(AtomicBool::new(false));
    *run = Some(Running { info: info.clone(), job: if in_job { job } else { 0 }, pid: child.id(), dir: dir.clone(), stop: stop.clone() });
    drop(run);
    let marker = Marker { fork_id: fork.id.clone(), mode: mode.id.clone(), mode_label: mode.label.clone(), started };
    let _ = fs::write(marker_path(state), serde_json::to_string(&marker).unwrap_or_default());

    // Mark last played now, so the library shows it while playing.
    {
        let mut lib = state.lib.lock().unwrap();
        if let Some(f) = lib.forks.iter_mut().find(|f| f.id == fork.id) {
            f.last_played = Some(started);
        }
        let _ = store::save(&state.data_dir, &lib);
    }
    let _ = app.emit(
        "run-state",
        RunStateEvent { fork_id: fork.id.clone(), running: true, mode_label: mode.label.clone(), started, exit_code: None, duration_secs: 0, stopped: false },
    );

    let app = app.clone();
    let state = state.clone();
    let fork = fork.clone();
    let told = Arc::new(AtomicBool::new(false));
    {
        // Explains a crash while its window still waits for Enter.
        let (app, state, fork, told, done) = (app.clone(), state.clone(), fork.clone(), told.clone(), done.clone());
        thread::spawn(move || {
            while !done.load(Ordering::Acquire) {
                if let Some(c) = fs::read_to_string(&exit_file).ok().and_then(|t| t.trim().parse::<i32>().ok()) {
                    told.store(true, Ordering::Release);
                    thread::sleep(Duration::from_millis(700)); // let the log's last lines arrive
                    say(&app, &state, &fork.id, "error", format!("■ the game ended with code {c}"));
                    explain(&app, &state, &fork, Some(c), started);
                    break;
                }
                thread::sleep(Duration::from_millis(500));
            }
            let _ = fs::remove_file(&exit_file);
        });
    }
    thread::spawn(move || {
        let discord = start_discord(&app, &state, &fork);
        let status = child.wait().ok();
        // The script can end while the game it started still runs: wait for the game's own
        // processes. Anything else the game opened (Discord, a browser) doesn't count.
        let j = if in_job { job } else { 0 };
        while !stop.load(Ordering::Acquire) {
            let alive = match procs::of_run(j, &dir) {
                Some(p) => !p.is_empty(),
                None => in_job && job_active(job) > 0,
            };
            if !alive {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
        if let Some(d) = discord {
            d.finish();
        }
        let stopped = stop.load(Ordering::Acquire);
        done.store(true, Ordering::Release);
        if let Some(t) = tail {
            let _ = t.join();
        }
        if in_job {
            unsafe { CloseHandle(job as HANDLE) };
        }
        let end = chrono::Utc::now().timestamp();
        let secs = (end - started).max(0) as u64;
        let code = status.and_then(|s| s.code());

        // A stopped larp run never reaches the script's own per-run copy of play.log: keep one here.
        let mut log_copy = None;
        if stopped && larp_like {
            if let Some(src) = fork.log_path.as_ref().map(PathBuf::from).filter(|p| p.is_file()) {
                let name = format!("play-{}-stopped.log", chrono::Local::now().format("%Y%m%d-%H%M%S"));
                let dst = src.with_file_name(name);
                if fs::copy(&src, &dst).is_ok() {
                    log_copy = Some(dst.to_string_lossy().into_owned());
                }
            }
        }

        let msg = if stopped {
            "■ stopped".to_string()
        } else {
            format!("■ exited with code {}", code.map(|c| c.to_string()).unwrap_or_else(|| "?".into()))
        };
        let lvl = if !stopped && code.unwrap_or(0) != 0 { "error" } else { "info" };
        let _ = tx.send(Line { src: "sys", lvl, text: format!("{msg} after {}", hm(secs)) });
        drop(tx);
        finish(&app, &state, &fork.id, started, end, code, stopped, log_copy);
        if !stopped && code.unwrap_or(0) != 0 && !told.load(Ordering::Acquire) {
            explain(&app, &state, &fork, code, started);
        }
    });
    Ok(info)
}

/// Names the known error behind a crash in the console, and keeps a report for an agent.
fn explain<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork: &Fork, code: Option<i32>, started: i64) {
    let mut log = crate::updater::console_text(state, &fork.id);
    if let Some(p) = crate::knowledge::newest_log(fork) {
        log.push('\n');
        log.push_str(&crate::knowledge::tail(&p, 128 * 1024));
    }
    let crashes = crate::knowledge::crash_log(fork, Some(started)).map(|c| c.1).unwrap_or_default();
    crate::updater::explain(app, state, &fork.id, code, &log, &crashes);
    let found = crate::knowledge::diagnose(code, &log, &crashes);
    let text = crate::knowledge::report(fork, code, &found, &crate::mods::enabled_names(fork), &log);
    let dir = state.data_dir.join("reports");
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(dir.join(format!("{}.md", fork.id)), text);
    }
}

fn hm(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, secs % 3600 / 60)
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

/// Playtime, the session record, and the event, once a run is over.
#[allow(clippy::too_many_arguments)]
fn finish<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork_id: &str, started: i64, end: i64, code: Option<i32>, stopped: bool, log_copy: Option<String>) {
    let secs = (end - started).max(0) as u64;
    let taken = state.run.lock().unwrap().take();
    let mode_label = taken.map(|r| r.info.mode_label).unwrap_or_default();
    store::append_session(
        &state.data_dir,
        &Session { fork_id: fork_id.to_string(), mode: mode_label.clone(), start: started, end, exit_code: code, stopped, log_copy, recovered: false },
    );
    {
        // Totals from the session file, not added onto whatever the library had.
        let mut lib = state.lib.lock().unwrap();
        crate::history::totals(&mut lib, &store::load_sessions(&state.data_dir));
        if let Some(f) = lib.forks.iter_mut().find(|f| f.id == fork_id) {
            f.last_played = Some(end);
        }
        let _ = store::save(&state.data_dir, &lib);
    }
    let _ = fs::remove_file(marker_path(state));
    let _ = app.emit(
        "run-state",
        RunStateEvent { fork_id: fork_id.to_string(), running: false, mode_label, started, exit_code: code, duration_secs: secs, stopped },
    );
}

/// At start: a run the last launcher didn't see end. Still playing: follow it again. Over: record
/// it, ending when its log was last written.
pub fn recover<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>) {
    let Some(m) = fs::read_to_string(marker_path(state)).ok().and_then(|t| serde_json::from_str::<Marker>(&t).ok()) else {
        return;
    };
    let Some(fork) = state.lib.lock().unwrap().forks.iter().find(|f| f.id == m.fork_id).cloned() else {
        let _ = fs::remove_file(marker_path(state));
        return;
    };
    let dir = PathBuf::from(&fork.path);
    let now = chrono::Utc::now().timestamp();
    if procs::from_dir(&dir).is_empty() {
        let log_end = fork
            .log_path
            .as_ref()
            .and_then(|p| fs::metadata(p).ok())
            .and_then(|md| md.modified().ok())
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .filter(|&t| t > m.started && t <= now);
        let end = log_end.unwrap_or(m.started);
        *state.run.lock().unwrap() =
            Some(Running { info: RunInfo { fork_id: m.fork_id.clone(), mode: m.mode, mode_label: m.mode_label, started: m.started }, job: 0, pid: 0, dir, stop: Arc::new(AtomicBool::new(false)) });
        finish(app, state, &m.fork_id, m.started, end, None, false, None);
        return;
    }

    let stop = Arc::new(AtomicBool::new(false));
    let info = RunInfo { fork_id: m.fork_id.clone(), mode: m.mode, mode_label: m.mode_label.clone(), started: m.started };
    *state.run.lock().unwrap() = Some(Running { info, job: 0, pid: 0, dir: dir.clone(), stop: stop.clone() });
    let (tx, rx) = mpsc::channel::<Line>();
    spawn_emitter(app.clone(), state.clone(), fork.id.clone(), rx);
    let _ = tx.send(Line { src: "sys", lvl: "info", text: format!("▶ {} · {}: still running from before the launcher restarted", fork.name, m.mode_label) });
    let done = Arc::new(AtomicBool::new(false));
    let since = SystemTime::now();
    let tail = fork.log_path.as_ref().map(|p| spawn_tail(PathBuf::from(p), since, done.clone(), tx.clone()));
    let _ = app.emit(
        "run-state",
        RunStateEvent { fork_id: fork.id.clone(), running: true, mode_label: m.mode_label, started: m.started, exit_code: None, duration_secs: 0, stopped: false },
    );
    let app = app.clone();
    let state = state.clone();
    thread::spawn(move || {
        let discord = start_discord(&app, &state, &fork);
        while !stop.load(Ordering::Acquire) && !procs::from_dir(&dir).is_empty() {
            thread::sleep(Duration::from_secs(1));
        }
        if let Some(d) = discord {
            d.finish();
        }
        let stopped = stop.load(Ordering::Acquire);
        done.store(true, Ordering::Release);
        if let Some(t) = tail {
            let _ = t.join();
        }
        let end = chrono::Utc::now().timestamp();
        let _ = tx.send(Line { src: "sys", lvl: "info", text: format!("{} after {}", if stopped { "■ stopped" } else { "■ ended" }, hm((end - m.started).max(0) as u64)) });
        drop(tx);
        finish(&app, &state, &fork.id, m.started, end, None, stopped, None);
    });
}

/// A game from the library already running, started outside the launcher (a .cmd, a shortcut).
pub fn outside_game(lib: &store::Library) -> Option<String> {
    lib.forks.iter().find_map(|f| {
        procs::from_dir(Path::new(&f.path)).first().map(|(_, exe)| {
            format!("{} is already running ({}): close it first", f.name, exe.file_name().unwrap_or_default().to_string_lossy())
        })
    })
}

pub fn stop(state: &Arc<AppState>) -> Result<(), String> {
    let run = state.run.lock().unwrap();
    let r = run.as_ref().ok_or("nothing is running")?;
    r.stop.store(true, Ordering::Release);
    // Only the game's own processes: a Discord or browser it opened stays.
    if let Some(p) = procs::of_run(r.job, &r.dir) {
        procs::kill(&p);
        return Ok(());
    }
    if r.job != 0 {
        if unsafe { TerminateJobObject(r.job as HANDLE, 1) } != 0 {
            return Ok(());
        }
    }
    Command::new("taskkill")
        .args(["/T", "/F", "/PID", &r.pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|_| ())
        .map_err(|e| format!("taskkill: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Instant;
    use tauri::Listener;

    #[test]
    fn log_in_run_folder() {
        let since = SystemTime::now() - Duration::from_secs(1);
        let logs = std::env::temp_dir().join(format!("fl-runlog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&logs);
        let run = logs.join("20261208-110000");
        fs::create_dir_all(&run).unwrap();
        fs::write(run.join("play.log"), "out").unwrap();
        assert_eq!(resolve_log(&logs, since), Some(run.join("play.log")));
        fs::write(run.join("play-err.log"), "log").unwrap();
        assert_eq!(resolve_log(&logs, since), Some(run.join("play-err.log")));
        // The compile step's progress is in play.log.
        std::thread::sleep(Duration::from_millis(50));
        let compile = logs.join("20261208-110100-compile");
        fs::create_dir_all(&compile).unwrap();
        fs::write(compile.join("play-err.log"), "log").unwrap();
        fs::write(compile.join("play.log"), "pipelines compiled 1 of 2").unwrap();
        assert_eq!(resolve_log(&logs, since), Some(compile.join("play.log")));
        // A file at the top (larp/darner style) still wins.
        fs::write(logs.join("play.log"), "top").unwrap();
        assert_eq!(resolve_log(&logs, since), Some(logs.join("play.log")));
        let _ = fs::remove_dir_all(&logs);
    }

    /// A larp-like build whose launch.ps1 prints, logs, waits and exits as the FAKE_* variables say.
    fn fake_build(root: &Path) -> String {
        let d = root.join("Fake-Larp");
        for s in ["bin", "game", "logs"] {
            fs::create_dir_all(d.join(s)).unwrap();
        }
        fs::write(d.join("bin/larp.exe"), "").unwrap();
        fs::write(d.join("game/game_scarlett_master.exe"), "").unwrap();
        fs::write(d.join("game-dir.txt"), d.join("game").to_string_lossy().as_bytes()).unwrap();
        for (n, a) in [("series-s.cmd", " -SeriesS"), ("series-x.cmd", "")] {
            fs::write(d.join(n), format!("@echo off\r\npowershell -File \"%~dp0bin\\launch.ps1\"{a}\r\npause\r\n")).unwrap();
        }
        let ps = r#"param([switch]$SeriesS, [switch]$Intro)
$esc = [char]27
Write-Host "$esc[32mstarting as an Xbox Series $(if ($SeriesS) { 'S' } else { 'X' })$esc[0m"
$log = Join-Path $PSScriptRoot '..\logs\play.log'
Set-Content $log '0.1 WARN first line'
$end = (Get-Date).AddSeconds([int]$env:FAKE_SECONDS)
$n = 1
while ((Get-Date) -lt $end) { Add-Content $log "0.2 INFO line $n"; $n++; Start-Sleep -Milliseconds 100 }
if ($env:FAKE_STRAY) { Start-Process ping.exe -ArgumentList '-n 60 127.0.0.1' -WindowStyle Hidden }
exit $(if ($env:FAKE_EXIT) { [int]$env:FAKE_EXIT } else { 3 })
"#;
        fs::write(d.join("bin/launch.ps1"), ps.replace("\\\\", "\\")).unwrap();
        d.to_string_lossy().into_owned()
    }

    fn wait_idle(state: &Arc<AppState>) {
        let t = Instant::now();
        while state.run.lock().unwrap().is_some() {
            assert!(t.elapsed() < Duration::from_secs(60), "run did not end");
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// The Rich Presence helper starts and ends with a game. Needs Python and the mod's helper:
    /// DRP_DIR=<folder with gta6_rpc.py> cargo test discord_helper -- --ignored --nocapture
    #[test]
    #[ignore]
    fn discord_helper_follows_the_game() {
        let root = std::env::temp_dir().join(format!("mist-drp-e2e-{}", std::process::id()));
        let dir = fake_build(&root);
        let data = root.join("launcher-data");
        let home = data.join("discord-rpc");
        fs::create_dir_all(&home).unwrap();
        for f in ["gta6_rpc.py", "config.json", "places.json"] {
            fs::copy(Path::new(&std::env::var("DRP_DIR").unwrap()).join(f), home.join(f)).unwrap();
        }
        let app = tauri::test::mock_app();
        let fork = crate::detect::detect(&dir).unwrap().fork;
        let state = Arc::new(AppState::new(
            data.clone(),
            store::Library { version: 1, forks: vec![fork.clone()], selected: None, settings: Default::default() },
        ));
        state.lib.lock().unwrap().settings.console_window = false;
        std::env::set_var("FAKE_SECONDS", "5");
        std::env::set_var("FAKE_EXIT", "0");
        let pythons = || -> Vec<u32> { procs::all().into_iter().filter(|(_, n)| n.eq_ignore_ascii_case("pythonw.exe")).map(|(p, _)| p).collect() };
        let before = pythons();
        let new = || pythons().into_iter().filter(|p| !before.contains(p)).count();

        // Without the script in the build nothing is started.
        launch(app.handle(), &state, &fork, "series-s").unwrap();
        thread::sleep(Duration::from_secs(3));
        assert_eq!(new(), 0, "not wanted");
        wait_idle(&state);

        let scripts = Path::new(&dir).join("bin").join("scripts");
        fs::create_dir_all(&scripts).unwrap();
        fs::write(scripts.join("discord_rpc.luau"), "").unwrap();
        let t = Instant::now();
        launch(app.handle(), &state, &fork, "series-s").unwrap();
        thread::sleep(Duration::from_secs(3));
        assert_eq!(new(), 1, "runs with the game");
        wait_idle(&state);
        assert!(t.elapsed() < Duration::from_secs(15), "the helper doesn't hold the run open");
        thread::sleep(Duration::from_secs(8));
        assert_eq!(new(), 0, "ends after the game");
        let said: Vec<String> = history(&state, &fork.id).into_iter().map(|l| l.text).collect();
        assert!(said.iter().any(|l| l.contains("Discord status: on")), "{said:?}");
        let _ = fs::remove_dir_all(&root);
    }

    /// Opens console windows for a few seconds: leave the keyboard alone. cargo test fake_fork -- --ignored --nocapture
    #[test]
    #[ignore]
    fn fake_fork_runs_tails_and_stops() {
        let root = std::env::temp_dir().join(format!("mist-fake-{}", std::process::id()));
        let dir = fake_build(&root);
        let data = root.join("launcher-data");
        let _ = fs::remove_dir_all(&data);
        let app = tauri::test::mock_app();
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        app.listen("console", move |e| {
            let v: serde_json::Value = serde_json::from_str(e.payload()).unwrap();
            for l in v["lines"].as_array().unwrap() {
                l2.lock().unwrap().push(format!(
                    "[{}|{}] {}",
                    l["src"].as_str().unwrap(),
                    l["lvl"].as_str().unwrap(),
                    l["text"].as_str().unwrap()
                ));
            }
        });
        let fork = crate::detect::detect(&dir).unwrap().fork;
        let state = Arc::new(AppState::new(
            data.clone(),
            store::Library { version: 1, forks: vec![fork.clone()], selected: None, settings: Default::default() },
        ));

        // Phases 1-2 run hidden with piped output; 3-4 in a console window.
        state.lib.lock().unwrap().settings.console_window = false;

        // 1: a run that ends by itself with exit code 3.
        std::env::remove_var("FAKE_EXIT");
        std::env::set_var("FAKE_SECONDS", "2");
        launch(app.handle(), &state, &fork, "series-s").unwrap();
        assert!(launch(app.handle(), &state, &fork, "series-x").is_err(), "second launch must be refused");
        wait_idle(&state);
        thread::sleep(Duration::from_millis(500));
        for l in lines.lock().unwrap().iter() {
            println!("{l}");
        }
        let all = lines.lock().unwrap().join("\n");
        assert!(all.contains("as an Xbox Series S"), "script stdout captured");
        assert!(all.contains("[log|info]") && all.contains("line 10"), "log tailed");
        assert!(!all.contains('\u{1b}'), "ansi stripped");
        assert!(all.contains("[log|warn]"), "warn level");
        let s = store::load_sessions(&data);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].exit_code, Some(3), "real exit code, not pause's");
        assert!(!s[0].stopped);
        let lib = store::load(&data);
        assert!(lib.forks[0].playtime_secs >= 2, "playtime counted");

        // 2: a long run stopped from the launcher ends the whole tree.
        lines.lock().unwrap().clear();
        std::env::set_var("FAKE_SECONDS", "60");
        let t = Instant::now();
        launch(app.handle(), &state, &fork, "series-x").unwrap();
        thread::sleep(Duration::from_secs(3));
        stop(&state).unwrap();
        wait_idle(&state);
        assert!(t.elapsed() < Duration::from_secs(15), "stop ended it quickly");
        let s = store::load_sessions(&data);
        assert_eq!(s.len(), 2);
        assert!(s[1].stopped);
        let copy = s[1].log_copy.clone().expect("log kept on stop");
        assert!(Path::new(&copy).is_file());
        assert!(lines.lock().unwrap().join("\n").contains("as an Xbox Series X"));
        let log = PathBuf::from(&dir).join("logs").join("play.log");
        thread::sleep(Duration::from_secs(1));
        let len1 = fs::metadata(&log).unwrap().len();
        thread::sleep(Duration::from_secs(2));
        assert_eq!(len1, fs::metadata(&log).unwrap().len(), "log stopped growing: the tree is dead");
        println!("stop ok, log copy {copy}");

        // 3: console window, a clean exit: the window closes and the run ends by itself.
        state.lib.lock().unwrap().settings.console_window = true;
        lines.lock().unwrap().clear();
        std::env::set_var("FAKE_SECONDS", "2");
        std::env::set_var("FAKE_EXIT", "0");
        launch(app.handle(), &state, &fork, "series-s").unwrap();
        wait_idle(&state);
        thread::sleep(Duration::from_millis(500));
        let all = lines.lock().unwrap().join("\n");
        assert!(all.contains("[log|info]") && all.contains("line 10"), "log tailed with a window");
        let s = store::load_sessions(&data);
        assert_eq!(s[2].exit_code, Some(0), "clean exit through start /wait");
        assert!(!s[2].stopped);

        // 4: console window, a crash: the window waits for Enter, so the run stays; Stop ends it.
        // Its cause is named in the console meanwhile, and a report is written.
        std::env::set_var("FAKE_EXIT", "-2005270523");
        launch(app.handle(), &state, &fork, "series-x").unwrap();
        thread::sleep(Duration::from_secs(8));
        assert!(state.run.lock().unwrap().is_some(), "window held open after the crash");
        let all = lines.lock().unwrap().join("\n");
        assert!(all.contains("MIST-E001") && all.contains("--doctor"), "{all}");
        let report = fs::read_to_string(data.join("reports").join(format!("{}.md", fork.id))).unwrap();
        assert!(report.contains("0x887A0005") && report.contains("MIST-E001"));
        stop(&state).unwrap();
        wait_idle(&state);
        let s = store::load_sessions(&data);
        assert_eq!(s.len(), 4);
        assert!(s[3].stopped);
        println!("console window ok");

        // 5: the game opens something else as it exits (Discord, a browser): the run still ends
        // when the game does, and that program is left alone.
        state.lib.lock().unwrap().settings.console_window = false;
        std::env::set_var("FAKE_EXIT", "0");
        std::env::set_var("FAKE_STRAY", "1");
        let pings = || -> Vec<u32> { procs::all().into_iter().filter(|(_, n)| n.eq_ignore_ascii_case("PING.EXE")).map(|(p, _)| p).collect() };
        let others = pings();
        let t = Instant::now();
        launch(app.handle(), &state, &fork, "series-s").unwrap();
        wait_idle(&state);
        std::env::remove_var("FAKE_STRAY");
        assert!(t.elapsed() < Duration::from_secs(20), "run ended with the game, not with the stray");
        let strays: Vec<u32> = pings().into_iter().filter(|p| !others.contains(p)).collect();
        assert!(!strays.is_empty(), "the stray is still running");
        procs::kill(&strays);
        let s = store::load_sessions(&data);
        assert_eq!(s.len(), 5);
        assert!(!fs::exists(data.join("running.json")).unwrap(), "marker removed");
        println!("stray ok");
        let _ = fs::remove_dir_all(&root);
    }
}
