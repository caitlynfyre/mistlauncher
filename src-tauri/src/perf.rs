//! Performance from the forks' own logs. larp-based forks log a window every ~5 s:
//! `times between presents over N frames: shortest a ms, median b, 95th percentile c, 99th d,
//! longest e`, next to `X fps, Y ms/frame (…), D draws/frame`. Darner logs `frame times: N frames,
//! median b ms, p95 c, p99 d, longest e` next to the same host line. One log file is one run.
//!
//! Windows drawing under MIN_DRAWS draws a frame are menus, loading screens and pipeline building:
//! they count as loading, not play. Each file is parsed once; results are cached by path, size and
//! modification time in data\perf-cache.json.

use crate::store::{self, Fork, Library};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MIN_DRAWS: f64 = 200.0;
const HITCH_MS: f64 = 100.0;
const MAX_POINTS: usize = 240;
/// Bump when parsing changes, so cached results are parsed again.
const VERSION: u32 = 5;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// Minutes since the run's first log line.
    pub t: f32,
    /// 1000 / median frame time.
    pub fps: f32,
    /// 1000 / 99th-percentile frame time.
    pub low: f32,
    /// Longest frame in the window, ms.
    pub worst: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub file: String,
    pub fork_id: Option<String>,
    /// "Series S" / "Series X" when the log says.
    pub console: Option<String>,
    pub start: i64,
    pub end: i64,
    /// Time in play (windows with real scenes).
    pub play_secs: f64,
    /// From the first log line to the first window in play.
    pub load_secs: Option<f64>,
    pub frames: u64,
    /// Frames shown / time in play.
    pub avg_fps: f64,
    /// 1000 / frame-weighted median of the windows' median frame times.
    pub median_fps: f64,
    /// 1000 / the slower of: the frame-weighted median of the windows' 99th-percentile frame times,
    /// and the frame time of the slowest 1% of play by the host's per-window average.
    pub low_fps: f64,
    pub worst_ms: f64,
    /// Stutters: windows in play whose longest frame took at least HITCH_MS and 3x the window's median.
    pub hitches: u32,
    pub points: Vec<Point>,
    /// Folders the log names (the fork's cache, data or bin), to tell forks sharing a log folder apart.
    #[serde(default)]
    pub mentions: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    version: u32,
    /// "path|size|mtime" -> run (None: a log without frame data).
    runs: HashMap<String, Option<Run>>,
}

fn strip(line: &str) -> String {
    if line.contains('\u{1b}') { crate::runner::strip_ansi(line) } else { line.to_string() }
}

/// The number right after the first `key` in `line`.
fn num_after(line: &str, key: &str) -> Option<f64> {
    let i = line.find(key)? + key.len();
    let rest = &line[i..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The number right before `key`.
fn num_before(line: &str, key: &str) -> Option<f64> {
    let i = line.find(key)?;
    let head = line[..i].trim_end();
    let start = head.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map(|p| p + 1).unwrap_or(0);
    head[start..].parse().ok()
}

fn timestamp(line: &str) -> Option<i64> {
    let tok = line.split_whitespace().next()?;
    if !tok.starts_with("20") {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(tok).ok().map(|t| t.timestamp_millis())
}

struct Window {
    at: i64,
    frames: f64,
    p50: f64,
    p99: f64,
    worst: f64,
}

/// A folder a log line names: `X:\...\` up to its `\cache\`, `\data\` or `\bin\`.
fn mentioned_dir(line: &str) -> Option<String> {
    for marker in ["\\cache\\", "\\data\\", "\\bin\\", "\\cache ", "\\data "] {
        if let Some(i) = line.find(marker) {
            let head = &line[..i];
            let start = head.rfind(|c: char| c == ' ' || c == '=' || c == '(' || c == '"')?;
            let dir = &head[start + 1..];
            if dir.len() > 3 && dir.as_bytes().get(1) == Some(&b':') {
                return Some(dir.to_string());
            }
        }
    }
    None
}

/// Parses one log. None when it holds no frame windows at all.
pub fn parse(path: &Path) -> Option<Run> {
    let f = fs::File::open(path).ok()?;
    let mut first: Option<i64> = None;
    let mut last: Option<i64> = None;
    let mut console = None;
    let mut mentions: Vec<String> = vec![];
    // (time, ms/frame, draws)
    let mut host: Option<(i64, f64, f64)> = None;
    let mut pending: Option<Window> = None;
    let mut play: Vec<(Window, f64)> = vec![]; // window, ms/frame
    let mut any_window = false;
    let mut first_play: Option<i64> = None;

    let settle = |w: Window, host: Option<(i64, f64, f64)>, play: &mut Vec<(Window, f64)>, first_play: &mut Option<i64>| {
        // The host line nearest the window (larp writes it right after; Darner every ~5 s).
        let (ms, draws) = match host {
            Some((t, ms, d)) if (t - w.at).abs() <= 10_000 => (ms, d),
            _ => return,
        };
        if draws < MIN_DRAWS || w.frames <= 0.0 || w.p50 <= 0.0 {
            return;
        }
        first_play.get_or_insert(w.at);
        let ms = if ms > 0.0 { ms } else { w.p50 };
        play.push((w, ms));
    };

    for (n, raw) in BufReader::new(f).lines().map_while(Result::ok).enumerate() {
        // Cheap pre-filter: most lines are neither.
        let interesting = raw.contains("presents over ")
            || raw.contains("frame times: ")
            || raw.contains("ms/frame")
            || (n < 4000 && (raw.contains(":\\") || raw.contains("console")));
        let ts = if raw.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) || raw.starts_with('\u{1b}') {
            if interesting || n % 50 == 0 { timestamp(&strip(&raw)) } else { None }
        } else {
            None
        };
        if let Some(t) = ts {
            first.get_or_insert(t);
            last = Some(t);
        }
        if !interesting {
            continue;
        }
        let line = strip(&raw);
        if n < 4000 {
            if console.is_none() {
                if line.contains("Xbox Series S") || line.contains("console=series-s") {
                    console = Some("Series S".to_string());
                } else if line.contains("Xbox Series X") || line.contains("console=series-x") {
                    console = Some("Series X".to_string());
                }
            }
            if mentions.len() < 6 {
                if let Some(d) = mentioned_dir(&line) {
                    if !mentions.iter().any(|m: &String| m.eq_ignore_ascii_case(&d)) {
                        mentions.push(d);
                    }
                }
            }
        }
        let Some(t) = ts.or_else(|| timestamp(&line)) else { continue };
        let window = if line.contains("times between presents over ") {
            Some(Window {
                at: t,
                frames: num_after(&line, "presents over ").unwrap_or(0.0),
                p50: num_after(&line, "median ").unwrap_or(0.0),
                p99: num_after(&line, "99th ").unwrap_or(0.0),
                worst: num_after(&line, "longest ").unwrap_or(0.0),
            })
        } else if line.contains("frame times: ") && line.contains(" frames, median ") {
            Some(Window {
                at: t,
                frames: num_after(&line, "frame times: ").unwrap_or(0.0),
                p50: num_after(&line, "median ").unwrap_or(0.0),
                p99: num_after(&line, "p99 ").unwrap_or(0.0),
                worst: num_after(&line, "longest ").unwrap_or(0.0),
            })
        } else {
            None
        };
        if let Some(w) = window {
            any_window = true;
            if let Some(p) = pending.take() {
                settle(p, host, &mut play, &mut first_play);
            }
            pending = Some(w);
            continue;
        }
        if line.contains(" fps, ") && line.contains("ms/frame") && line.contains("draws/frame") {
            let ms = num_after(&line, " fps, ").unwrap_or(0.0);
            let draws = num_before(&line, " draws/frame").unwrap_or(0.0);
            host = Some((t, ms, draws));
            if let Some(p) = pending.take() {
                settle(p, host, &mut play, &mut first_play);
            }
        }
    }
    if let Some(p) = pending.take() {
        settle(p, host, &mut play, &mut first_play);
    }
    if !any_window {
        return None;
    }
    let start = first.unwrap_or(0);
    let end = last.unwrap_or(start);

    let frames: f64 = play.iter().map(|(w, _)| w.frames).sum();
    let play_ms: f64 = play.iter().map(|(w, ms)| w.frames * ms).sum();
    let wmedian = |vals: Vec<(f64, f64)>| -> f64 {
        let mut v = vals;
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let total: f64 = v.iter().map(|x| x.1).sum();
        let mut acc = 0.0;
        for (x, w) in &v {
            acc += w;
            if acc >= total / 2.0 {
                return *x;
            }
        }
        0.0
    };
    let p50 = wmedian(play.iter().map(|(w, _)| (w.p50, w.frames)).collect());
    let p99 = wmedian(play.iter().filter(|(w, _)| w.p99 > 0.0).map(|(w, _)| (w.p99, w.frames)).collect());
    let inv = |ms: f64| if ms > 0.0 { 1000.0 / ms } else { 0.0 };
    // The slowest 1% of frames by the host's own per-window frame time. Darner's frame-time
    // lines are 1-second samples that miss stalls between them; this catches those.
    let host_low = {
        let mut v: Vec<(f64, f64)> = play.iter().map(|(w, ms)| (*ms, w.frames)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        let total: f64 = v.iter().map(|x| x.1).sum();
        let mut acc = 0.0;
        let mut out = 0.0;
        for (ms, wt) in &v {
            acc += wt;
            out = *ms;
            if acc >= total * 0.01 {
                break;
            }
        }
        out
    };

    // The timeline, in at most MAX_POINTS buckets of consecutive windows.
    let per = play.len().div_ceil(MAX_POINTS).max(1);
    let points = play
        .chunks(per)
        .map(|c| {
            let fr: f64 = c.iter().map(|(w, _)| w.frames).sum::<f64>().max(1.0);
            let p50: f64 = c.iter().map(|(w, _)| w.p50 * w.frames).sum::<f64>() / fr;
            let p99: f64 = c.iter().map(|(w, _)| w.p99.max(w.p50) * w.frames).sum::<f64>() / fr;
            Point {
                t: ((c[0].0.at - start) as f64 / 60_000.0) as f32,
                fps: inv(p50) as f32,
                low: inv(p99) as f32,
                worst: c.iter().map(|(w, _)| w.worst).fold(0.0, f64::max) as f32,
            }
        })
        .collect();

    Some(Run {
        file: path.to_string_lossy().into_owned(),
        fork_id: None,
        console,
        start: start / 1000,
        end: end / 1000,
        play_secs: play_ms / 1000.0,
        load_secs: first_play.map(|t| (t - start) as f64 / 1000.0),
        frames: frames as u64,
        avg_fps: if play_ms > 0.0 { frames * 1000.0 / play_ms } else { 0.0 },
        median_fps: inv(p50),
        low_fps: inv(p99.max(host_low)),
        worst_ms: play.iter().map(|(w, _)| w.worst).fold(0.0, f64::max),
        hitches: play.iter().filter(|(w, _)| w.worst >= HITCH_MS.max(3.0 * w.p50)).count() as u32,
        points,
        mentions,
    })
}

/// The folder a fork's logs go to.
fn log_dir(f: &Fork) -> Option<PathBuf> {
    let p = PathBuf::from(f.log_path.as_deref()?);
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("log")) || p.is_file() {
        p.parent().map(Path::to_path_buf)
    } else {
        Some(p)
    }
}

fn is_run_log(p: &Path) -> bool {
    let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    n.ends_with(".log") && !n.contains("preload") && !n.contains("profile")
}

fn cache_path(data: &Path) -> PathBuf {
    data.join("perf-cache.json")
}

/// Every run of every fork, newest first. Parses only logs it hasn't seen.
pub fn runs(data: &Path, lib: &Library) -> Vec<Run> {
    // One reader at a time: a second one finds the work done in the cache.
    static READING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = READING.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache: Cache = fs::read_to_string(cache_path(data)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if cache.version != VERSION {
        cache = Cache { version: VERSION, runs: HashMap::new() };
    }
    // Which forks write into which folder.
    let mut dirs: HashMap<String, (PathBuf, Vec<&Fork>)> = HashMap::new();
    for f in &lib.forks {
        if let Some(d) = log_dir(f) {
            dirs.entry(d.to_string_lossy().to_lowercase()).or_insert_with(|| (d.clone(), vec![])).1.push(f);
        }
    }
    let mut out: Vec<Run> = vec![];
    let mut seen_keys = vec![];
    let mut dirty = false;
    for (dir, forks) in dirs.values() {
        // Doomsday keeps one folder per run (logs\<yyyyMMdd-HHmmss>\, the game's log in play-err.log);
        // its listing and compile steps (-list, -compile) are not play.
        let mut files: Vec<PathBuf> = vec![];
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
                if !n.ends_with("-list") && !n.ends_with("-compile") && p.join("play-err.log").is_file() {
                    files.push(p.join("play-err.log"));
                }
            } else {
                files.push(p);
            }
        }
        for p in files {
            if !is_run_log(&p) {
                continue;
            }
            let Ok(m) = fs::metadata(&p) else { continue };
            let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            let key = format!("{}|{}|{mtime}", p.to_string_lossy().to_lowercase(), m.len());
            seen_keys.push(key.clone());
            let run = match cache.runs.get(&key) {
                Some(r) => r.clone(),
                None => {
                    let r = parse(&p);
                    cache.runs.insert(key, r.clone());
                    dirty = true;
                    r
                }
            };
            let Some(mut run) = run else { continue };
            // The fork the log names wins; else the only fork writing here.
            let named = lib.forks.iter().find(|f| run.mentions.iter().any(|m| m.eq_ignore_ascii_case(f.path.trim_end_matches('\\'))));
            run.fork_id = named.map(|f| f.id.clone()).or_else(|| (forks.len() == 1).then(|| forks[0].id.clone()));
            if run.fork_id.is_some() {
                out.push(run);
            }
        }
    }
    // play.log is a copy of the newest play-*.log: one run, counted once.
    out.sort_by(|a, b| b.start.cmp(&a.start).then(b.file.len().cmp(&a.file.len())));
    out.dedup_by(|a, b| a.start == b.start && a.frames == b.frames && a.fork_id == b.fork_id);
    out.retain(|r| r.play_secs > 0.0 || r.end - r.start > 60);

    // Forget logs that are gone.
    let before = cache.runs.len();
    cache.runs.retain(|k, _| seen_keys.contains(k));
    if dirty || cache.runs.len() != before {
        if let Ok(j) = serde_json::to_vec(&cache) {
            let _ = store::write_atomic(&cache_path(data), &j, false);
        }
    }
    out
}

/// One fact about a run: what it ran with (settings, upscaler, resolution), how much memory it
/// took, which warnings it logged. Compared by (group, key) with the run before.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub group: String,
    pub key: String,
    pub value: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RunDetails {
    pub file: String,
    pub items: Vec<Detail>,
    /// What could not be read (no settings snapshot, no header).
    pub notes: Vec<String>,
}

/// Header keys that differ every start without meaning anything (addresses, binding counts).
const NOISY: [&str; 4] = ["mapped at", "title dll", "bound", "build"];

/// A header line of larp-family logs: a lowercase key in a 15-column field, then its value.
fn header_line(line: &str) -> Option<(String, String)> {
    let b = line.as_bytes();
    if b.len() <= 15 || !b[0].is_ascii_lowercase() || b[14] != b' ' || b[15] == b' ' {
        return None;
    }
    let key = line[..15].trim_end();
    if !key.bytes().all(|c| c.is_ascii_lowercase() || c == b' ') || key.contains("  ") {
        return None;
    }
    Some((key.to_string(), line[15..].trim().to_string()))
}

/// `key=value` (up to a space) in a log line.
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let i = line.find(key)? + key.len();
    let rest = &line[i..];
    Some(rest.split([' ', ';', ',']).next().unwrap_or(rest).trim_matches('"'))
}

/// A warning's text with its numbers taken out, so the same warning counts once across runs.
fn warning_key(line: &str) -> Option<String> {
    let lvl = if line.contains(" WARN ") { "WARN" } else if line.contains(" ERROR ") { "ERROR" } else { return None };
    let after = line.split_once(&format!(" {lvl} "))?.1;
    // Drop the module path (`doomsday_gpu::regions: `).
    let msg = after.split_once(": ").map(|(m, rest)| if m.contains("::") || m.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { rest } else { after }).unwrap_or(after);
    // Streamline's own lines carry a clock in brackets.
    let msg = msg.rsplit_once("] ").filter(|_| msg.starts_with("Streamline")).map(|(_, m)| m).unwrap_or(msg);
    let mut out = String::new();
    let mut last_digit = false;
    for c in msg.chars() {
        if c.is_ascii_digit() {
            if !last_digit {
                out.push('#');
            }
            last_digit = true;
        } else {
            last_digit = false;
            out.push(c);
        }
        if out.len() >= 110 {
            out.push('…');
            break;
        }
    }
    Some(format!("{lvl}: {}", out.trim()))
}

fn ini_items(text: &str, out: &mut Vec<Detail>) {
    let mut section = String::new();
    for l in text.lines() {
        let l = l.trim();
        if l.is_empty() || l.starts_with(';') || l.starts_with('#') {
            continue;
        }
        if l.starts_with('[') && l.ends_with(']') {
            section = l[1..l.len() - 1].to_string();
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let group = if section.is_empty() { "Settings".to_string() } else { format!("Settings · {section}") };
            out.push(Detail { group, key: k.trim().to_string(), value: v.trim().to_string() });
        }
    }
}

/// What a run ran with, read from its log (and, for Doomsday, its run folder: play.log's header,
/// the settings.ini copy, the launcher's command line and the mods loader's lines).
pub fn details(file: &Path) -> RunDetails {
    let mut items: Vec<Detail> = vec![];
    let mut notes: Vec<String> = vec![];
    let push = |items: &mut Vec<Detail>, g: &str, k: &str, v: String| items.push(Detail { group: g.into(), key: k.into(), value: v });

    // A Doomsday run folder: logs\<stamp>\play-err.log, the header in play.log beside it.
    let run_dir = file.parent().filter(|d| file.file_name().is_some_and(|n| n == "play-err.log") && d.join("play.log").is_file()).map(Path::to_path_buf);
    let header_src = run_dir.as_ref().map(|d| d.join("play.log")).unwrap_or_else(|| file.to_path_buf());

    // The header.
    let mut counts: HashMap<String, usize> = HashMap::new();
    if let Ok(f) = fs::File::open(&header_src) {
        let mut changes = 0;
        for (n, raw) in BufReader::new(f).lines().map_while(Result::ok).enumerate() {
            // Settings changed in the layer's in-game menu, anywhere in the run.
            if raw.starts_with("settings ") && raw.contains("menu: ") {
                if let Some((_, v)) = header_line(&strip(&raw)) {
                    changes += 1;
                    let v = v.trim_start_matches("menu: ");
                    // "frame_generation off -> 2x, at once, by the layer; written to …"
                    let short = v.split(", at once").next().unwrap_or(v).split("; written").next().unwrap_or(v);
                    push(&mut items, "Changed in game", &format!("change {changes}"), short.to_string());
                }
                continue;
            }
            if n >= 400 {
                continue;
            }
            let line = strip(&raw);
            if line.starts_with("Mod ") && line.contains(" loaded") {
                push(&mut items, "Mods", line.trim_start_matches("Mod ").split(" loaded").next().unwrap_or(""), "loaded".into());
                continue;
            }
            let Some((k, v)) = header_line(&line) else { continue };
            if NOISY.contains(&k.as_str()) {
                continue;
            }
            let n = counts.entry(k.clone()).or_insert(0);
            *n += 1;
            let key = if *n == 1 { k.clone() } else { format!("{k} {n}") };
            let v: String = v.chars().take(300).collect();
            push(&mut items, "Run", &key, v);
        }
    }
    if counts.is_empty() {
        notes.push("This log has no start-up header (console, settings, upscaler).".into());
    }

    // The timestamped log: the upscaler's sizes, the window, memory peaks, warnings.
    let (mut proc_mb, mut card_mb, mut budget_mb, mut ram_mb) = (0f64, 0f64, 0f64, 0f64);
    let mut warns: HashMap<String, u32> = HashMap::new();
    let mut order: Vec<String> = vec![];
    let mut first_ts: Option<i64> = None;
    if let Ok(f) = fs::File::open(file) {
        for raw in BufReader::new(f).lines().map_while(Result::ok) {
            if !(raw.contains(" WARN ")
                || raw.contains(" ERROR ")
                || raw.contains("feature made")
                || raw.contains("swap chain: presenting")
                || raw.contains("memory: process")
                || (first_ts.is_none() && raw.starts_with("20")))
            {
                continue;
            }
            let line = strip(&raw);
            if first_ts.is_none() {
                first_ts = timestamp(&line);
            }
            if line.contains("DLSS: feature made") || line.contains("FSR: feature made") {
                let who = if line.contains("DLSS:") { "DLSS" } else { "FSR" };
                let render = field(&line, "render=").unwrap_or("?");
                let output = field(&line, "output=").unwrap_or("?");
                let preset = field(&line, "preset=").map(|p| format!(", preset {p}")).unwrap_or_default();
                push(&mut items, "Picture", "upscaling", format!("{who} {render} → {output}{preset}"));
            } else if line.contains("swap chain: presenting") {
                if let (Some(w), Some(h)) = (field(&line, "width="), field(&line, "height=")) {
                    push(&mut items, "Picture", "window", format!("{w}x{h}"));
                }
            } else if line.contains("memory: process") {
                proc_mb = proc_mb.max(num_after(&line, "memory: process ").unwrap_or(0.0));
                card_mb = card_mb.max(num_after(&line, "; card ").unwrap_or(0.0));
                budget_mb = budget_mb.max(num_after(&line, "in use of a budget of ").unwrap_or(0.0));
                ram_mb = ram_mb.max(num_after(&line, "the PC's RAM ").unwrap_or(0.0));
            }
            if let Some(k) = warning_key(&line) {
                let c = warns.entry(k.clone()).or_insert(0);
                if *c == 0 {
                    order.push(k);
                }
                *c += 1;
            }
        }
    }
    // Keep only the last upscaling / window line of each (the size it settled on).
    let mut seen: Vec<(String, String)> = vec![];
    items.reverse();
    items.retain(|d| {
        if d.group != "Picture" {
            return true;
        }
        let id = (d.group.clone(), d.key.clone());
        if seen.contains(&id) {
            return false;
        }
        seen.push(id);
        true
    });
    items.reverse();
    if proc_mb > 0.0 {
        push(&mut items, "Memory (peak)", "game process", format!("{proc_mb:.0} MB"));
    }
    if card_mb > 0.0 {
        let pct = if budget_mb > 0.0 { format!(" ({:.0}% of {budget_mb:.0} MB)", card_mb * 100.0 / budget_mb) } else { String::new() };
        push(&mut items, "Memory (peak)", "graphics card", format!("{card_mb:.0} MB{pct}"));
    }
    if ram_mb > 0.0 {
        push(&mut items, "Memory (peak)", "PC RAM in use", format!("{ram_mb:.0} MB"));
    }
    for k in order.iter().take(40) {
        push(&mut items, "Warnings", k, format!("{}×", warns[k]));
    }

    if let Some(dir) = &run_dir {
        // The title's settings as this run started.
        match fs::read_to_string(dir.join("settings.ini")) {
            Ok(t) => ini_items(&t, &mut items),
            Err(_) => notes.push("No settings.ini copy in this run's folder.".into()),
        }
        let stamp = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let package = dir.parent().and_then(Path::parent);
        // Doomsday's launcher writes the command line it started with.
        if let Some(pkg) = package {
            if let Ok(t) = fs::read_to_string(pkg.join("data").join("launcher").join(format!("run-{stamp}.log"))) {
                if let Some(cmd) = t.lines().find_map(|l| l.strip_prefix("launcher: ")) {
                    let args = cmd.split_once("launch.ps1").map(|(_, a)| a.trim()).unwrap_or(cmd);
                    push(&mut items, "Run", "started with", args.to_string());
                }
            }
            // Mods the winmm loader loaded at this start (its lines carry Unix seconds).
            if let (Ok(t), Some(start)) = (fs::read_to_string(pkg.join("mods").join("mods-loader.log")), first_ts) {
                let start = start / 1000;
                let mut last_block: Vec<(String, String)> = vec![];
                let mut block_at = 0i64;
                for l in t.lines() {
                    let Some(rest) = l.strip_prefix('[') else { continue };
                    let Some((secs, msg)) = rest.split_once("] ") else { continue };
                    let Ok(secs) = secs.parse::<i64>() else { continue };
                    if secs > start + 5 {
                        break;
                    }
                    if msg.starts_with("mods loader") {
                        last_block.clear();
                        block_at = secs;
                    } else if let Some((name, what)) = msg.split_once(": ") {
                        last_block.push((name.to_string(), what.to_string()));
                    }
                }
                if block_at >= start - 60 {
                    for (n, w) in last_block {
                        push(&mut items, "Mods", &n, w);
                    }
                }
            }
        }
    } else {
        notes.push("No per-run settings snapshot: this build keeps one log file per run, not a run folder.".into());
    }
    RunDetails { file: file.to_string_lossy().into_owned(), items, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_pieces() {
        assert_eq!(header_line("console        Xbox Series S"), Some(("console".into(), "Xbox Series S".into())));
        assert_eq!(header_line("ui layout      output 1920x1080"), Some(("ui layout".into(), "output 1920x1080".into())));
        assert_eq!(header_line("2026-12-08T04:01:22Z  INFO x"), None);
        assert_eq!(header_line("Mod persistent-vehicles loaded (D:\\x)."), None);
        let w = "2026-12-08T04:01:26.590032Z  WARN doomsday_gpu::descriptor::host: host view heap: title slots past 606782 read a null slot count=1245184";
        assert_eq!(warning_key(w).as_deref(), Some("WARN: host view heap: title slots past # read a null slot count=#"));
        let d = "2026-12-08T03:15:55.950750Z  INFO doomsday_gpu::dlss: DLSS: feature made render=960x544 output=1920x1080 perf_quality=0 preset=\"M\" flags=0x4b";
        assert_eq!(field(d, "render="), Some("960x544"));
        assert_eq!(field(d, "preset="), Some("M"));
    }

    /// Reads a real run's details: DETAIL_FILE=<play-err.log or play-*.log>.
    #[test]
    #[ignore]
    fn real_details() {
        let f = PathBuf::from(std::env::var("DETAIL_FILE").expect("DETAIL_FILE"));
        let d = details(&f);
        for i in &d.items {
            println!("{:<22} {:<40} {}", i.group, i.key, i.value);
        }
        println!("notes: {:?}", d.notes);
    }

    #[test]
    fn numbers() {
        let l = "2026-12-06T21:46:05.826569Z  INFO larp_gpu::host: times between presents over 153 frames: shortest 7.0 ms, median 16.6, 95th percentile 18.2, 99th 48.8, longest 590.3; change from one to the next: median 0.6 ms";
        assert_eq!(num_after(l, "presents over "), Some(153.0));
        assert_eq!(num_after(l, "median "), Some(16.6));
        assert_eq!(num_after(l, "99th "), Some(48.8));
        let h = "2026-12-06T21:46:05.827388Z  INFO larp_gpu::host: 37.0 fps, 27.0 ms/frame (1.1 ms preparing), 1240 draws/frame; dropped";
        assert_eq!(num_after(h, " fps, "), Some(27.0));
        assert_eq!(num_before(h, " draws/frame"), Some(1240.0));
        assert_eq!(timestamp(l).map(|t| t % 60_000), Some(5_826));
        assert_eq!(
            mentioned_dir("dstorage store: read dir=D:\\Games\\Larp-2.0\\cache\\dstorage entries=9860").as_deref(),
            Some("D:\\Games\\Larp-2.0")
        );
        assert_eq!(mentioned_dir("title          7952987A, storage D:\\Games\\Larp-1.1.12\\data\\7952987A/storage").as_deref(), Some("D:\\Games\\Larp-1.1.12"));
    }

    #[test]
    fn synthetic_log() {
        let dir = std::env::temp_dir().join(format!("fl-perf-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("play-1.log");
        let mut s = String::from("console        Xbox Series S\n");
        // 60 s of loading (menu, 11 draws), then 120 s of play at ~30 fps with one hitch.
        for i in 0..36 {
            let t = format!("2026-12-07T10:{:02}:{:02}.000000Z", i * 5 / 60, i * 5 % 60);
            let (med, draws, longest) = if i < 12 { (16.7, 11, 20.0) } else if i == 20 { (33.3, 3000, 250.0) } else { (33.3, 3000, 40.0) };
            s += &format!("{t}  INFO larp_gpu::host: times between presents over 150 frames: shortest 10 ms, median {med}, 95th percentile 36, 99th 40.0, longest {longest}; change\n");
            s += &format!("{t}  INFO larp_gpu::host: 30.0 fps, {med} ms/frame (0.3 ms preparing), {draws} draws/frame; dropped\n");
        }
        fs::write(&p, s).unwrap();
        let r = parse(&p).unwrap();
        assert_eq!(r.console.as_deref(), Some("Series S"));
        assert_eq!(r.load_secs, Some(60.0));
        assert!((r.avg_fps - 30.03).abs() < 0.1, "{}", r.avg_fps);
        assert!((r.low_fps - 25.0).abs() < 0.01);
        assert_eq!(r.hitches, 1);
        assert_eq!(r.points.len(), 24);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Parses the real logs of the real library and prints a summary.
    #[test]
    #[ignore]
    fn real_logs() {
        let data = PathBuf::from(std::env::var("PERF_DATA").expect("PERF_DATA"));
        let lib = store::load(&data);
        let t = std::time::Instant::now();
        let runs = runs(&data, &lib);
        println!("{} runs in {:?}", runs.len(), t.elapsed());
        if let Ok(out) = std::env::var("PERF_DUMP") {
            fs::write(out, serde_json::to_vec(&runs).unwrap()).unwrap();
        }
        for r in &runs {
            println!(
                "{:<18} {:<9} {} play {:>5.0} min load {:>5.1} min | avg {:>5.1} med {:>5.1} 1%low {:>5.1} worst {:>6.0} ms hitches {:>3} | {} pts | {}",
                r.fork_id.as_deref().unwrap_or("?"),
                r.console.as_deref().unwrap_or("-"),
                chrono::DateTime::from_timestamp(r.start, 0).unwrap().with_timezone(&chrono::Local).format("%m-%d %H:%M"),
                r.play_secs / 60.0,
                r.load_secs.unwrap_or(0.0) / 60.0,
                r.avg_fps,
                r.median_fps,
                r.low_fps,
                r.worst_ms,
                r.hitches,
                r.points.len(),
                Path::new(&r.file).file_name().unwrap().to_string_lossy()
            );
        }
    }
}
