//! The forks' commented ini files as editable options.
//!
//! `options.ini` (the package's launch options) and `settings.ini` (the layer's settings for the
//! title) document every key in the comment above it. Choices come from that comment: a
//! `Values: a, b, c.` line (settings.ini) or `on or off`, else suggestions from the list after a colon.
//! A change rewrites only the value on its own line: comments, order, BOM and line ends stay. Each
//! save snapshots the file first.

use crate::store::{self, Fork};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub section: String,
    pub key: String,
    pub value: String,
    pub title: String,
    pub desc: String,
    pub choices: Vec<String>,
    /// Only the listed choices are valid.
    pub exhaustive: bool,
    /// Environment variable that wins over this key (settings.ini says which).
    pub env: Option<String>,
    /// Set when another file's value wins over this one at launch.
    pub overridden_by: Option<String>,
    pub line: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IniFile {
    pub id: String,
    pub label: String,
    pub path: String,
    pub exists: bool,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize, Debug)]
pub struct Change {
    pub line: usize,
    pub key: String,
    pub value: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub path: String,
    pub file_id: String,
    pub created: i64,
}

fn strip_parens(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Text up to the first sentence end (". " or a final ".").
fn first_sentence(s: &str) -> &str {
    let end = s.find(". ").unwrap_or(s.len());
    s[..end].trim_end_matches('.')
}

fn split_list(s: &str) -> Vec<String> {
    strip_parens(s)
        .replace(" or ", ", ")
        .split(',')
        .map(|t| t.trim().trim_end_matches('.').trim().to_string())
        .filter(|t| !t.is_empty() && !t.starts_with("or ") && t.len() <= 24)
        .collect()
}

fn choices_of(comment: &str) -> (Vec<String>, bool) {
    if let Some(i) = comment.find("Values: ") {
        let list = first_sentence(&comment[i + 8..]);
        let all: Vec<String> = list.split(", ").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        // "0 to 4" is a range, not a value: keep the plain values as suggestions, allow any input.
        let ranged = all.iter().any(|s| s.contains(" to "));
        return (all.into_iter().filter(|s| !s.contains(" to ")).collect(), !ranged);
    }
    let plain = strip_parens(comment);
    if plain.contains("on or off") && !plain.contains("full") {
        return (vec!["on".into(), "off".into()], true);
    }
    // "…: 30, 40, 60." / "…: default, or a number…" / "…: on (…), full (…), or off."
    if let Some(i) = plain.rfind(": ") {
        let list = first_sentence(&plain[i + 2..]);
        let toks: Vec<String> = split_list(list).into_iter().filter(|t| !t.contains(' ')).collect();
        if !toks.is_empty() {
            return (toks, false);
        }
    }
    (vec![], false)
}

fn env_of(comment: &str) -> Option<String> {
    let i = comment.find("LARP_")?;
    let rest = &comment[i..];
    let name: String = rest.chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_').collect();
    rest[name.len()..].trim_start().starts_with("wins").then_some(name)
}

fn title_of(key: &str, comment: &str) -> (String, String) {
    let first = first_sentence(comment);
    if !first.is_empty() && first.len() <= 40 && !first.contains(':') {
        let rest = comment[first.len()..].trim_start_matches('.').trim().to_string();
        return (first.to_string(), rest);
    }
    let mut t = key.replace('_', " ");
    if let Some(c) = t.get(..1) {
        t = c.to_uppercase() + &t[1..];
    }
    (t, comment.to_string())
}

pub fn parse(text: &str) -> Vec<Entry> {
    let mut out = vec![];
    let mut section = String::new();
    let mut comment: Vec<String> = vec![];
    for (n, raw) in text.lines().enumerate() {
        let l = raw.trim().trim_start_matches('\u{feff}');
        if l.is_empty() {
            comment.clear();
        } else if let Some(c) = l.strip_prefix(';').or_else(|| l.strip_prefix('#')) {
            comment.push(c.trim().to_string());
        } else if l.starts_with('[') && l.ends_with(']') {
            section = l[1..l.len() - 1].to_string();
            comment.clear();
        } else if let Some((k, v)) = l.split_once('=') {
            let c = comment.join(" ");
            let (choices, exhaustive) = choices_of(&c);
            let (title, desc) = title_of(k.trim(), &c);
            out.push(Entry {
                section: section.clone(),
                key: k.trim().to_string(),
                value: v.trim().to_string(),
                title,
                desc,
                choices,
                exhaustive,
                env: env_of(&c),
                overridden_by: None,
                line: n,
            });
            comment.clear();
        }
    }
    out
}

/// `LARP_X` → options.ini key, from the launch script's `$env:LARP_X = ... $opt['key']` lines.
fn env_map(fork: &Fork) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let text = fs::read_to_string(Path::new(&fork.path).join("bin").join("launch.ps1")).unwrap_or_default();
    for line in text.lines() {
        let Some(e) = line.find("$env:LARP_") else { continue };
        let Some(o) = line.find("$opt['") else { continue };
        let env: String = line[e + 5..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let key: String = line[o + 6..].chars().take_while(|c| *c != '\'').collect();
        m.insert(env, key);
    }
    m
}

/// VODKA's launch options live in launcher-config.json (what vodka-launcher.exe's settings page writes), not in an ini.
/// They are shown here as one more file: `line` is the row's index in VODKA_OPTIONS, a change sets that key under "launch".
const VODKA_FILE: &str = "vodkalaunch";
const ONOFF: &[&str] = &["on", "off"];
const MB: &str = "blank = the build's own choice";

struct Opt {
    key: &'static str,
    title: &'static str,
    desc: &'static str,
    kind: char, // b bool, s string, i integer or blank, f number or blank
    default: &'static str,
    choices: &'static [&'static str],
    exhaustive: bool,
}

const fn opt(key: &'static str, title: &'static str, desc: &'static str, kind: char, default: &'static str, choices: &'static [&'static str]) -> Opt {
    Opt { key, title, desc, kind, default, choices, exhaustive: true }
}

const VODKA_OPTIONS: &[Opt] = &[
    opt("resolution", "Resolution", "Size of the game window (the title makes its window and back buffers once, at start). 16:10 sizes start VI-Ultrawide's patches.", 's', "default",
        &["default", "3840x2400", "3840x2160", "2560x1600", "2560x1440", "1920x1200", "1920x1080", "1680x1050", "1664x936", "1280x800", "1280x720"]),
    opt("dlssPreset", "DLSS render preset", "Transformer / CNN render preset for DLSS. default = the layer's own (preset K).", 's', "default",
        &["default", "M", "L", "K", "J", "E", "D", "C", "B", "A"]),
    opt("dlssInt8", "DLSS INT8 acceleration (RTX 20/30)", "INT8 Tensor Core kernels for DLSS SR and Ray Reconstruction. off = stock FP16; auto-* picks per quality mode; m-/l- force preset M or L. Needs the dlss-int8 runtime.", 's', "off",
        &["off", "auto-precision", "auto-performance", "m-int8", "m-perf", "l-int8", "l-perf"]),
    opt("useMfgUnlocker", "Built-in MFG-Unlocker", "Native DLSS frame generation (2x-4x) + Reflex on RTX 20/30/40/50 through the bundled MFG-Unlocker.", 'b', "on", ONOFF),
    opt("ultimateEdition", "Owned add-on: Ultimate Edition", "Turn on only if you own the Ultimate Edition content.", 'b', "off", ONOFF),
    opt("viceCityPack", "Owned add-on: Vice City pack", "Turn on only if you own the Vice City pack.", 'b', "off", ONOFF),
    opt("ultrawide", "Ultrawide", "VI-Ultrawide's aspect, camera and UI patches.", 'b', "off", ONOFF),
    opt("gameLanguage", "Game language", "Language of the game's own text. auto = follow Windows.", 's', "auto",
        &["auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU", "pl-PL", "ko-KR", "zh-CN", "zh-TW"]),
    opt("allowTearing", "Allow tearing", "Present with tearing allowed (lower latency with variable refresh). off sets LARP_NO_TEARING.", 'b', "on", ONOFF),
    opt("vsync", "V-Sync", "Wait for the display's refresh.", 'b', "off", ONOFF),
    opt("asyncCompute", "Async compute queue", "Use the GPU's separate compute queue.", 'b', "on", ONOFF),
    opt("weatherFix", "Weather fix", "The layer's weather correction (experimental).", 'b', "off", ONOFF),
    opt("subrenderWorkers", "Recording threads", "Threads that record the frame's draws (5 to 8). More = more CPU use.", 'i', "8", &["5", "6", "7", "8"]),
    opt("lazyPipelines", "Lazy pipelines", "Make pipelines when first needed instead of before the game starts (faster start, hitches later).", 'b', "off", ONOFF),
    opt("hidePipelineBanner", "Hide \"Compiling pipelines\" banner", "Hides the top-of-screen banner while pipelines compile in the background.", 'b', "off", ONOFF),
    opt("perfOverlay", "Performance overlay at start", "Shows the F9 performance HUD from the start.", 'b', "off", ONOFF),
    opt("mipBias", "Texture mip bias", "Added to the texture level bias (negative = sharper). Blank = default.", 'f', "", &["-2", "-1", "-0.5", "0", "0.5", "1"]),
    opt("keptMipsMb", "Kept mips (MB)", "Texture mip data kept in memory. Blank = default.", 'i', "", &[]),
    opt("streamBudget", "Stream budget (MB)", "Streaming memory budget (--stream-budget). Blank = the build's own.", 'i', "", &[]),
    opt("cardBudget", "Card budget (MB)", "Video memory budget (--card-budget). Blank = the build's own.", 'i', "", &[]),
    opt("dstorageCacheGb", "DirectStorage cache cap (GB)", "Cap for the on-disk DirectStorage cache. Blank = default.", 'i', "", &[]),
    opt("dsTriggers", "DualSense adaptive triggers", "Only while a PlayStation pad is connected.", 'b', "on", ONOFF),
    opt("dsHaptics", "DualSense haptics", "Only while a PlayStation pad is connected.", 'b', "on", ONOFF),
    opt("dsTriggerStrength", "DualSense trigger strength", "How hard the adaptive triggers push back.", 's', "strong", &["strong", "medium", "weak", "off"]),
    Opt { key: "dsLightbar", title: "DualSense lightbar", desc: "dynamic follows the game; off or a colour name the layer knows.", kind: 's', default: "dynamic", choices: &["dynamic", "off"], exhaustive: false },
];

fn vodka_entries(path: &Path) -> Vec<Entry> {
    let json: serde_json::Value = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::Value::Null);
    let launch = json.get("launch");
    VODKA_OPTIONS
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let value = match launch.and_then(|l| l.get(o.key)) {
                Some(serde_json::Value::Bool(b)) => (if *b { "on" } else { "off" }).to_string(),
                Some(serde_json::Value::String(t)) => t.clone(),
                Some(serde_json::Value::Number(n)) => n.to_string(),
                Some(serde_json::Value::Null) => String::new(),
                _ => o.default.to_string(),
            };
            Entry {
                section: "launch".into(),
                key: o.key.into(),
                value,
                title: o.title.into(),
                desc: if o.kind == 'i' || o.kind == 'f' { format!("{} ({MB})", o.desc.trim_end_matches('.')) } else { o.desc.into() },
                choices: o.choices.iter().map(|c| c.to_string()).collect(),
                exhaustive: o.exhaustive && o.kind != 'i' && o.kind != 'f' || o.key == "subrenderWorkers",
                env: None,
                overridden_by: None,
                line: i,
            }
        })
        .collect()
}

fn vodka_write(data: &Path, fork: &Fork, path: &Path, changes: &[Change]) -> Result<(), String> {
    let mut json: serde_json::Value = match fs::read_to_string(path) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| format!("launcher-config.json is not valid JSON: {e}"))?,
        Err(_) => serde_json::json!({}),
    };
    let root = json.as_object_mut().ok_or("launcher-config.json: not an object")?;
    let launch = root.entry("launch").or_insert_with(|| serde_json::json!({})).as_object_mut().ok_or("launcher-config.json: launch is not an object")?;
    for c in changes {
        let o = VODKA_OPTIONS.get(c.line).filter(|o| o.key == c.key).ok_or("the option list changed: reload")?;
        let v = c.value.trim();
        let val = match o.kind {
            'b' => match v.to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => serde_json::Value::Bool(true),
                "off" | "false" | "0" => serde_json::Value::Bool(false),
                _ => return Err(format!("{}: on or off", o.title)),
            },
            'i' => {
                if v.is_empty() || v.eq_ignore_ascii_case("default") {
                    if o.key == "subrenderWorkers" { return Err("Recording threads: 5 to 8".into()); }
                    serde_json::Value::Null
                } else {
                    let n: u64 = v.parse().map_err(|_| format!("{}: a whole number", o.title))?;
                    if o.key == "subrenderWorkers" && !(5..=8).contains(&n) { return Err("Recording threads: 5 to 8".into()); }
                    serde_json::json!(n)
                }
            }
            'f' => {
                if v.is_empty() || v.eq_ignore_ascii_case("default") {
                    serde_json::Value::Null
                } else {
                    let n: f64 = v.parse().map_err(|_| format!("{}: a number", o.title))?;
                    serde_json::json!(n)
                }
            }
            _ => {
                if o.exhaustive && !o.choices.contains(&v) { return Err(format!("{}: pick one of {}", o.title, o.choices.join(", "))); }
                if v.is_empty() { return Err(format!("{}: not empty", o.title)); }
                serde_json::Value::String(v.to_string())
            }
        };
        launch.insert(o.key.to_string(), val);
    }
    snapshot(data, &fork.id, VODKA_FILE, path)?;
    let mut out = serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?;
    out.push(b'\n');
    store::write_atomic(path, &out, false).map_err(|e| format!("writing {}: {e}", path.display()))
}

pub fn paths(fork: &Fork) -> Vec<(String, String, PathBuf)> {
    let mut v = vec![];
    if fork.family == "vodka" {
        v.push((VODKA_FILE.into(), "VODKA launch options (launcher-config.json)".into(), Path::new(&fork.path).join("launcher-config.json")));
    }
    if fork.family == "clancy" {
        v.push(("clancylaunch".into(), "Clancy launch settings".into(), Path::new(&fork.path).join("launcher.ini")));
        // Launcher-owned picture choices are edited above; F10's additional options stay here.
        if let Some(t) = fork.data_dir.as_deref().and_then(crate::saves::title_dir) {
            v.push(("menu".into(), "Clancy display and input (menu_style.ini)".into(), t.join("menu_style.ini")));
            v.push(("controls".into(), "Keyboard and controller bindings".into(), t.join("controls.ini")));
        }
    }
    // larp-dilih's native start reads its launcher's settings, not options.ini (that file is for the plain scripts).
    if fork.family == "larp" || fork.family == "gimzzy" {
        v.push(("options".into(), "Launch options (options.ini)".into(), Path::new(&fork.path).join("options.ini")));
    }
    if let Some(t) = fork.data_dir.as_deref().and_then(crate::saves::title_dir) {
        let p = t.join("settings.ini");
        if p.is_file() {
            v.push(("settings".into(), "Game settings (settings.ini)".into(), p));
        }
    }
    v
}

pub fn read(fork: &Fork) -> Vec<IniFile> {
    if fork.family == "clancy" {
        let p = Path::new(&fork.path).join("launcher.ini");
        if !p.is_file() {
            let template = include_str!("../scripts/clancy-settings.ini");
            let text = template.replace("game_dir = ", &format!("game_dir = {}", fork.game_dir.as_deref().unwrap_or("")));
            let _ = store::write_atomic(&p, text.as_bytes(), false);
        }
    }
    let mut files: Vec<IniFile> = paths(fork)
        .into_iter()
        .map(|(id, label, p)| {
            if id == VODKA_FILE {
                return IniFile { id, label, exists: true, path: p.to_string_lossy().into_owned(), entries: vodka_entries(&p) };
            }
            let mut text = fs::read_to_string(&p).unwrap_or_default();
            if id == "clancylaunch" {
                let present = parse(&text);
                for e in parse(include_str!("../scripts/clancy-settings.ini")) {
                    if !present.iter().any(|x| x.key == e.key) { text.push_str(&format!("\n{} = {}\n", e.key, e.value)); }
                }
                let _ = store::write_atomic(&p, text.as_bytes(), false);
            }
            let mut entries = parse(&text);
            if id == "clancylaunch" {
                let template = parse(include_str!("../scripts/clancy-settings.ini"));
                entries.retain(|e| template.iter().any(|m| m.key == e.key && m.section != "Launcher metadata"));
                for e in &mut entries {
                    if let Some(m) = template.iter().find(|m| m.key == e.key) {
                        e.section = m.section.clone(); e.title = m.title.clone(); e.desc = m.desc.clone();
                        e.choices = m.choices.clone(); e.exhaustive = m.exhaustive;
                    }
                }
            }
            IniFile { id, label, exists: p.is_file(), path: p.to_string_lossy().into_owned(), entries }
        })
        .collect();
    // Which settings.ini values an options.ini value replaces at launch.
    let envs = env_map(fork);
    let opts: HashMap<String, String> = files
        .iter()
        .find(|f| f.id == "options")
        .map(|f| f.entries.iter().map(|e| (e.key.clone(), e.value.clone())).collect())
        .unwrap_or_default();
    for f in files.iter_mut().filter(|f| f.id == "settings") {
        for e in f.entries.iter_mut() {
            let Some(env) = &e.env else { continue };
            let Some(k) = envs.get(env) else { continue };
            if let Some(v) = opts.get(k).filter(|v| !v.is_empty() && v.as_str() != "default") {
                if v != &e.value {
                    e.overridden_by = Some(format!("options.ini {k} = {v}"));
                }
            }
        }
    }
    if fork.family == "clancy" {
        let owned = ["language", "resolution", "frame_rate", "upscaler", "upscaler_mode", "upscaler_sharpening", "frame_generation", "frame_generator", "exposure", "texture_detail", "texture_upgrades_a_frame", "first_person", "vsync", "display_mode", "output", "prompts", "controls", "ds_triggers", "perf_overlay", "fg_backend"];
        for f in files.iter_mut().filter(|f| f.id == "settings" || f.id == "menu") {
            for e in &mut f.entries {
                if owned.contains(&e.key.as_str()) { e.overridden_by = Some("Clancy launch settings".into()); }
            }
        }
    }
    files
}

fn snap_dir(data: &Path, fork_id: &str) -> PathBuf {
    data.join("ini-snapshots").join(fork_id)
}

fn snapshot(data: &Path, fork_id: &str, file_id: &str, path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    let dir = snap_dir(data, fork_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!("{file_id}-{}.ini", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"));
    fs::copy(path, dir.join(name)).map_err(|e| format!("snapshot: {e}"))?;
    let mut all: Vec<PathBuf> = fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&format!("{file_id}-"))))
        .collect();
    all.sort();
    while all.len() > 30 {
        let _ = fs::remove_file(all.remove(0));
    }
    Ok(())
}

pub fn snapshots(data: &Path, fork_id: &str) -> Vec<Snapshot> {
    let mut v: Vec<Snapshot> = fs::read_dir(snap_dir(data, fork_id)).into_iter().flatten().flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let file_id = name.split('-').next()?.to_string();
            let created = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
            Some(Snapshot { path: e.path().to_string_lossy().into_owned(), file_id, created })
        })
        .collect();
    v.sort_by(|a, b| b.created.cmp(&a.created));
    v
}

/// Rewrites the values on the given lines, keeping everything else byte for byte.
pub fn write(data: &Path, fork: &Fork, file_id: &str, changes: &[Change]) -> Result<(), String> {
    let (_, _, path) = paths(fork).into_iter().find(|(id, ..)| id == file_id).ok_or("no such file")?;
    if file_id == VODKA_FILE {
        return vodka_write(data, fork, &path, changes);
    }
    let bytes = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    for c in changes {
        if c.value.contains(['\n', '\r']) {
            return Err(format!("{}: one line only", c.key));
        }
        let l = lines.get_mut(c.line).ok_or("the file changed on disk: reload it")?;
        let cr = l.ends_with('\r');
        let body = l.trim_end_matches('\r').to_string();
        let (k, _) = body.split_once('=').ok_or("the file changed on disk: reload it")?;
        if k.trim().trim_start_matches('\u{feff}') != c.key {
            return Err("the file changed on disk: reload it".into());
        }
        // Keep the file's own spacing: "key = value" or "key=value".
        let sep = if k.ends_with(' ') { "= " } else { "=" };
        *l = format!("{k}{sep}{}{}", c.value.trim(), if cr { "\r" } else { "" });
    }
    snapshot(data, &fork.id, file_id, &path)?;
    store::write_atomic(&path, lines.join("\n").as_bytes(), false).map_err(|e| format!("writing {}: {e}", path.display()))
}

pub fn restore(data: &Path, fork: &Fork, snapshot_path: &str) -> Result<(), String> {
    let snap = PathBuf::from(snapshot_path);
    if !snap.starts_with(snap_dir(data, &fork.id)) {
        return Err("not a snapshot of this build".into());
    }
    let file_id = snap.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('-').next()).ok_or("bad snapshot")?.to_string();
    let (_, _, path) = paths(fork).into_iter().find(|(id, ..)| *id == file_id).ok_or("no such file")?;
    snapshot(data, &fork.id, &file_id, &path)?;
    let bytes = fs::read(&snap).map_err(|e| e.to_string())?;
    store::write_atomic(&path, &bytes, false).map_err(|e| e.to_string())
}

/// The game folder for every larp-family fork: options.ini game_dir and game-dir.txt, where present.
pub fn set_game_dir(data: &Path, fork: &Fork, dir: &str) -> Result<bool, String> {
    let mut touched = false;
    if fork.family == "clancy" {
        let p = Path::new(&fork.path).join("launcher.ini");
        read(fork); // makes launcher.ini when there is none
        let text = fs::read_to_string(&p).map_err(|e| e.to_string())?;
        let e = parse(&text).into_iter().find(|e| e.key == "game_dir").ok_or("game_dir missing in launcher.ini")?;
        write(data, fork, "clancylaunch", &[Change { line: e.line, key: e.key, value: dir.into() }])?;
        return Ok(true);
    }
    let opts = Path::new(&fork.path).join("options.ini");
    if let Ok(text) = fs::read_to_string(&opts) {
        if let Some(e) = parse(&text).into_iter().find(|e| e.key == "game_dir") {
            write(data, fork, "options", &[Change { line: e.line, key: e.key, value: dir.into() }])?;
            touched = true;
        }
    }
    let txt = Path::new(&fork.path).join("game-dir.txt");
    if txt.is_file() {
        store::write_atomic(&txt, dir.as_bytes(), false).map_err(|e| e.to_string())?;
        touched = true;
    }
    // A fresh release folder has neither: the launch scripts read game-dir.txt.
    if !touched && ["larp", "gimzzy", "dilih", "vodka"].contains(&fork.family.as_str()) {
        store::write_atomic(&txt, dir.as_bytes(), false).map_err(|e| e.to_string())?;
        touched = true;
    }
    Ok(touched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clancy_framegen_roundtrip_and_restore_preserves_other_choices() {
        let dir = std::env::temp_dir().join(format!("fl-clancy-ini-{}", std::process::id()));
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("bin/clancy.exe"), "").unwrap();
        let original = include_str!("../scripts/clancy-settings.ini");
        fs::write(dir.join("launcher.ini"), original).unwrap();
        let fork = crate::detect::detect(&dir.to_string_lossy()).unwrap().fork;
        let data = dir.join("history");
        let files = read(&fork);
        let file = files.iter().find(|f| f.id == "clancylaunch").unwrap();
        assert!(file.entries.len() >= 40);
        assert!(!file.entries.iter().any(|e| e.key == "crash_seen"));
        let fg = file.entries.iter().find(|e| e.key == "frame_generation").unwrap();
        assert!(fg.exhaustive && fg.choices.contains(&"mvfg 3x".into()) && fg.choices.contains(&"xess 2x".into()));
        write(&data, &fork, "clancylaunch", &[Change { line: fg.line, key: fg.key.clone(), value: "mvfg 3x".into() }]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("launcher.ini")).unwrap(), original.replace("frame_generation = off", "frame_generation = mvfg 3x"));
        let snap = snapshots(&data, &fork.id).remove(0);
        restore(&data, &fork, &snap.path).unwrap();
        assert_eq!(fs::read_to_string(dir.join("launcher.ini")).unwrap(), original);
        set_game_dir(&data, &fork, r"C:\Game with spaces").unwrap();
        assert_eq!(crate::detect::detect(&fork.path).unwrap().fork.game_dir.as_deref(), Some(r"C:\Game with spaces"));
        let _ = fs::remove_dir_all(dir);
    }

    fn bare(dir: &Path, family: &str) -> Fork {
        Fork {
            id: "t".into(), name: "t".into(), path: dir.to_string_lossy().into(), family: family.into(), version: None,
            modes: vec![], default_mode: "".into(), log_path: None, data_dir: None, game_dir: None, icon: None, background: None,
            playtime_secs: 0, last_played: None, added: 0, favorite: false, intro: false, placeholder: None, save_separate: false, source: None, pinned: false,
        }
    }

    /// VODKA launch options: read from, and written back into, launcher-config.json (nothing else changes).
    #[test]
    fn vodka_launch_options_round_trip() {
        let dir = std::env::temp_dir().join(format!("mist-vodka-opts-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let fork = bare(&dir, "vodka");
        let data = dir.join("appdata");
        let get = |f: &IniFile, k: &str| f.entries.iter().find(|e| e.key == k).unwrap().clone();
        let load = || read(&fork).into_iter().find(|x| x.id == VODKA_FILE).unwrap();
        // No config: add-ons are only reported as owned once the player says so.
        assert_eq!((get(&load(), "ultimateEdition").value.as_str(), get(&load(), "viceCityPack").value.as_str()), ("off", "off"));
        fs::write(dir.join("launcher-config.json"), r#"{"paths":{"gameDir":"D:\\Game"},"theme":{"preset":"ember"},"launch":{"dlssPreset":"M","useMfgUnlocker":true}}"#).unwrap();
        let file = load();
        assert_eq!((get(&file, "dlssPreset").value.as_str(), get(&file, "useMfgUnlocker").value.as_str()), ("M", "on"));
        let ch = |k: &str, v: &str| { let e = get(&file, k); Change { line: e.line, key: e.key, value: v.into() } };
        write(&data, &fork, VODKA_FILE, &[ch("dlssPreset", "K"), ch("dlssInt8", "m-int8"), ch("vsync", "on"), ch("mipBias", "-0.5"), ch("streamBudget", "4096"), ch("gameLanguage", "de-DE")]).unwrap();
        let now = load();
        assert_eq!((get(&now, "dlssPreset").value.as_str(), get(&now, "dlssInt8").value.as_str(), get(&now, "vsync").value.as_str()), ("K", "m-int8", "on"));
        assert_eq!((get(&now, "mipBias").value.as_str(), get(&now, "streamBudget").value.as_str()), ("-0.5", "4096"));
        let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("launcher-config.json")).unwrap()).unwrap();
        assert_eq!((j["paths"]["gameDir"].as_str(), j["theme"]["preset"].as_str()), (Some("D:\\Game"), Some("ember")), "untouched");
        assert!(write(&data, &fork, VODKA_FILE, &[ch("dlssPreset", "Z")]).is_err());
        assert!(write(&data, &fork, VODKA_FILE, &[ch("subrenderWorkers", "12")]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_commented_files() {
        let s = "[picture]\n; Resolution. Values: default, 1920x1080, 1280x720. LARP_RESOLUTION wins.\nresolution = default\n; Upscaler mode. Values: default, quality, ultra performance.\nupscaler_mode = default\n";
        let e = parse(s);
        assert_eq!(e[0].title, "Resolution");
        assert!(e[0].exhaustive && e[0].choices == ["default", "1920x1080", "1280x720"], "{:?}", e[0]);
        assert_eq!(e[0].env.as_deref(), Some("LARP_RESOLUTION"));
        assert!(e[1].choices.contains(&"ultra performance".to_string()), "{:?}", e[1].choices);
        let o = parse("; Frames a second the game aims for: 30, 40, 60.\nframe_rate = 30\n; Reverb: on or off.\naudio_reverb = on\n");
        assert_eq!(o[0].choices, ["30", "40", "60"]);
        assert!(o[1].exhaustive && o[1].choices == ["on", "off"]);
    }

    #[test]
    fn write_keeps_everything_else() {
        let dir = std::env::temp_dir().join(format!("fl-ini-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = "\u{feff}; A comment.\r\nframe_rate = 30\r\n\r\n; Other: on or off.\r\nkeyboard = on\r\n";
        fs::write(dir.join("options.ini"), src).unwrap();
        let f = bare(&dir, "larp");
        let data = dir.join("data");
        write(&data, &f, "options", &[Change { line: 1, key: "frame_rate".into(), value: "60".into() }]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("options.ini")).unwrap(), src.replace("frame_rate = 30", "frame_rate = 60"));
        assert_eq!(snapshots(&data, "t").len(), 1);
        assert!(write(&data, &f, "options", &[Change { line: 4, key: "frame_rate".into(), value: "1".into() }]).is_err(), "stale line refused");
        restore(&data, &f, &snapshots(&data, "t").last().unwrap().path).unwrap();
        assert_eq!(fs::read_to_string(dir.join("options.ini")).unwrap(), src);
        let _ = fs::remove_dir_all(&dir);
    }
}
