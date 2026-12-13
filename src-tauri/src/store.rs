//! The launcher's own data: the library (forks, art, playtime) and the session log.
//!
//! Everything lives in `data\` next to the launcher's exe (portable: copy the folder, keep the library).
//! `MIST_DATA` overrides the location. Every save writes a temp file, keeps the previous good
//! file as `library.json.bak`, then swaps the temp file in, so a crash mid-save never loses the library.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    /// Stable id, e.g. `series-s`.
    pub id: String,
    /// What the play button says, e.g. `Series S`.
    pub label: String,
    /// Script or exe, relative to the fork's folder.
    pub script: String,
    /// Short hint under the label (fidelity, preset...).
    #[serde(default)]
    pub hint: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Fork {
    pub id: String,
    pub name: String,
    pub path: String,
    /// larp | gimzzy | darner | generic
    pub family: String,
    #[serde(default)]
    pub version: Option<String>,
    pub modes: Vec<Mode>,
    pub default_mode: String,
    /// The log the fork writes while playing: a file, or a folder whose newest file is the log.
    #[serde(default)]
    pub log_path: Option<String>,
    /// Folder holding saves/settings (data\7952987A's parent), when known.
    #[serde(default)]
    pub data_dir: Option<String>,
    #[serde(default)]
    pub game_dir: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub playtime_secs: u64,
    #[serde(default)]
    pub last_played: Option<i64>,
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub favorite: bool,
    /// Keep the game's intro video (passes -Intro to larp-family scripts).
    #[serde(default)]
    pub intro: bool,
    /// Hero image from placeholders\ assigned once, kept until the user picks their own.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Keep this fork's save out of auto sync (test forks).
    #[serde(default)]
    pub save_separate: bool,
    /// Git repo the fork's exe is built from, for update mode.
    #[serde(default)]
    pub source: Option<Source>,
    /// Kept at its version after an "install as a new build" update: the new build follows the source.
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// Local clone the exe is built from.
    pub repo: String,
    #[serde(default = "origin")]
    pub remote: String,
    /// `branch`: follow a remote branch (own commits are kept on top). `tag`: follow the newest release tag.
    #[serde(default = "branch_mode")]
    pub track: String,
    /// Remote branch followed in branch mode; empty = the remote's default branch.
    #[serde(default)]
    pub branch: String,
    /// Build command run in the repo.
    pub build: String,
    /// Built file, relative to the repo.
    pub artifact: String,
    /// Where it goes, relative to the fork's folder (may be the same file as the artifact).
    pub dest: String,
    #[serde(default)]
    pub last_check: Option<i64>,
    /// Set when the remote has something newer: its short sha or tag.
    #[serde(default)]
    pub available: Option<String>,
    /// The exe replaced by the last update, kept for roll back.
    #[serde(default)]
    pub previous: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
}

fn origin() -> String {
    "origin".into()
}
fn branch_mode() -> String {
    "branch".into()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Before each launch, bring in the newest save from any fork.
    #[serde(default = "yes")]
    pub auto_sync: bool,
    /// While a game runs, close the window to the tray (frees the web view's memory).
    #[serde(default = "yes")]
    pub tray_while_playing: bool,
    /// Hours between update checks; 0 = only by hand.
    #[serde(default = "six")]
    pub update_check_hours: u32,
    /// Save backups kept per save folder.
    #[serde(default = "twenty")]
    pub backups_keep: u32,
    /// Run the game in its own console window, as the fork's .cmd files do.
    #[serde(default = "yes")]
    pub console_window: bool,
    /// Where new builds are cloned and packaged; None = beside the builds already in the library.
    #[serde(default)]
    pub builds_dir: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { auto_sync: true, tray_while_playing: true, update_check_hours: 6, backups_keep: 20, console_window: true, builds_dir: None }
    }
}
fn yes() -> bool {
    true
}
fn six() -> u32 {
    6
}
fn twenty() -> u32 {
    20
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub forks: Vec<Fork>,
    #[serde(default)]
    pub selected: Option<String>,
    #[serde(default)]
    pub settings: Settings,
}

fn one() -> u32 {
    1
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub fork_id: String,
    pub mode: String,
    pub start: i64,
    pub end: i64,
    pub exit_code: Option<i32>,
    pub stopped: bool,
    #[serde(default)]
    pub log_copy: Option<String>,
    /// Added afterwards from the fork's log: the launcher wasn't watching when it was played.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recovered: bool,
}

pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("MIST_DATA") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    exe.parent().unwrap_or(Path::new(".")).join("data")
}

fn lib_file(dir: &Path) -> PathBuf {
    dir.join("library.json")
}

pub fn load(dir: &Path) -> Library {
    let main = lib_file(dir);
    let bak = dir.join("library.json.bak");
    for p in [&main, &bak] {
        if let Ok(text) = fs::read_to_string(p) {
            match serde_json::from_str::<Library>(&text) {
                Ok(lib) => return lib,
                Err(e) => eprintln!("library: {} unreadable ({e}), trying the backup", p.display()),
            }
        }
    }
    Library { version: 1, ..Default::default() }
}

/// Write `bytes` to `path` without ever leaving a half-written file behind.
pub fn write_atomic(path: &Path, bytes: &[u8], keep_backup: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if keep_backup && path.exists() {
        let bak = PathBuf::from(format!("{}.bak", path.display()));
        let _ = fs::copy(path, bak);
    }
    fs::rename(&tmp, path)
}

pub fn save(dir: &Path, lib: &Library) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(lib).map_err(|e| e.to_string())?;
    write_atomic(&lib_file(dir), &json, true).map_err(|e| format!("saving the library: {e}"))
}

/// Held while the session list is changed, so a run that ends during an import isn't lost.
pub static SESSIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn append_session(dir: &Path, s: &Session) {
    let _guard = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let line = match serde_json::to_string(s) {
        Ok(l) => l,
        Err(_) => return,
    };
    let _ = fs::create_dir_all(dir);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("sessions.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Rewrites the whole session list (through a temp file, so a crash can't leave half of it).
/// The caller holds `SESSIONS`.
pub fn save_sessions(dir: &Path, all: &[Session]) -> Result<(), String> {
    let mut text = String::new();
    for s in all {
        text.push_str(&serde_json::to_string(s).map_err(|e| e.to_string())?);
        text.push('\n');
    }
    let tmp = dir.join("sessions.jsonl.tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dir.join("sessions.jsonl")).map_err(|e| e.to_string())
}

pub fn load_sessions(dir: &Path) -> Vec<Session> {
    fs::read_to_string(dir.join("sessions.jsonl"))
        .map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}
