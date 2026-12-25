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
use std::sync::OnceLock;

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
    /// A line shown above the options (a newer VODKA than Mist Launcher's lists).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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

/// VODKA 0.9.0's launch options (launcher/src-tauri/src/config.rs, LaunchOptions), the ones its Play turns into the
/// game's start. Left out: console and skipIntro (Mist Launcher's own mode and intro switch), rt (Play always passes
/// hardware), prepareMode, autoMinimize and autoRuntimes (vodka-launcher.exe's own work), mfgUnlocker (a path).
const RESOLUTIONS: &[&str] = &["default", "5120x2160", "5120x1440", "3840x2400", "3840x2160", "3840x1600", "3840x1080", "3440x1440", "2880x1920", "2880x1800",
    "2560x1600", "2560x1440", "2560x1080", "2160x1440", "1920x1200", "1920x1080", "1680x1050", "1664x936", "1600x1200", "1600x900", "1440x1080", "1440x900",
    "1280x960", "1280x800", "1280x720"];

const VODKA_OPTIONS: &[Opt] = &[
    opt("resolution", "Resolution", "Size of the game window, set once at start. default = Auto: the largest size of the display's shape that the console allows (Series S up to 2560x1440), or the whole display with Ultrawide.", 's', "default", RESOLUTIONS),
    opt("dlssPreset", "DLSS render preset", "Transformer / CNN render preset for DLSS. default = Auto: model M for Performance and L for Ultra Performance on RTX 40/50, K otherwise.", 's', "default",
        &["default", "M", "L", "K", "J", "E", "D", "C", "B", "A"]),
    opt("dlssInt8", "DLSS INT8 acceleration (RTX 20/30)", "INT8 Tensor Core kernels for DLSS SR and Ray Reconstruction (faster Ray Reconstruction on RTX 20/30). off = stock FP16; auto-* picks per quality mode; m-/l- force preset M or L. Needs the dlss-int8 runtime.", 's', "off",
        &["off", "auto-precision", "auto-performance", "m-int8", "m-perf", "l-int8", "l-perf"]),
    opt("useMfgUnlocker", "Unlock frame generation", "DLSS frame generation on RTX 20/30 (and 3x/4x on RTX 40) through the bundled MFG-Unlocker, loaded only when the card needs it, so DLSS FG can be switched on live in F10.", 'b', "on", ONOFF),
    opt("ultimateEdition", "Owned add-on: Ultimate Edition", "Turn on only if you own the Ultimate Edition content.", 'b', "off", ONOFF),
    opt("viceCityPack", "Owned add-on: Vice City pack", "Turn on only if you own the Vice City pack.", 'b', "off", ONOFF),
    opt("ultrawide", "Ultrawide", "VI-Ultrawide's aspect, camera and UI patches. Only with Resolution default: the game then fills the whole display.", 'b', "off", ONOFF),
    opt("gameLanguage", "Game language", "Language of the game's own text. auto = follow Windows.", 's', "auto",
        &["auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU", "pl-PL", "ko-KR", "zh-CN", "zh-TW"]),
    opt("rainFix", "Rain Fix", "Restores missing rainfall in free roam (on by default since VODKA 0.9.0). Also in F10.", 'b', "on", ONOFF),
    opt("noLetterbox", "No letterbox", "Removes the cinematic black bars of cutscenes and the idle camera.", 'b', "off", ONOFF),
    opt("allowTearing", "Allow tearing", "Present with tearing allowed (lower latency with variable refresh). off sets LARP_NO_TEARING.", 'b', "on", ONOFF),
    opt("vsync", "V-Sync", "Wait for the display's refresh.", 'b', "off", ONOFF),
    opt("asyncCompute", "Async compute queue", "Use the GPU's separate compute queue.", 'b', "on", ONOFF),
    opt("weatherFix", "Weather fix", "The layer's weather correction (experimental).", 'b', "off", ONOFF),
    opt("subrenderWorkers", "Recording threads", "Threads that record the frame's draws. 0 = Auto (from the CPU's threads), else 5 to 8.", 'i', "0", &["0", "5", "6", "7", "8"]),
    opt("lazyPipelines", "Lazy pipelines", "Make pipelines when first needed instead of before the game starts (faster start, hitches later).", 'b', "off", ONOFF),
    opt("hidePipelineBanner", "Hide \"Compiling pipelines\" banner", "Hides the top-of-screen banner while pipelines compile in the background.", 'b', "off", ONOFF),
    opt("perfOverlay", "Performance overlay at start", "Shows the F9 performance HUD from the start.", 'b', "off", ONOFF),
    opt("mipBias", "Texture mip bias", "Added to the texture level bias (negative = sharper). Blank = default.", 'f', "", &["-2", "-1", "-0.5", "0", "0.5", "1"]),
    opt("keptMipsMb", "Kept mips (MB)", "Texture mip data kept in memory. Blank = default.", 'i', "", &[]),
    opt("streamBudget", "Stream budget (MB)", "Streaming memory budget (--stream-budget, at least 512). Blank = the build's own.", 'i', "", &[]),
    opt("cardBudget", "Card budget (MB)", "Video memory budget (--card-budget, at least 512). Blank = the build's own.", 'i', "", &[]),
    opt("dstorageCacheGb", "DirectStorage cache cap (GB)", "Cap for the on-disk DirectStorage cache. Blank = default.", 'i', "", &[]),
    opt("disableNativeMods", "Turn off VODKA's mods folder", "Starts without loading the DLLs in mods\\ (sets LARP_NO_MODS). Mods loaded by other means, such as VISE, are not affected.", 'b', "off", ONOFF),
    opt("gpuCrashDiagnostics", "GPU crash diagnostics", "D3D12 DRED breadcrumbs for reports on GPU crashes (LARP_D3D12_DRED). Costs some speed.", 'b', "off", ONOFF),
    opt("dsInput", "PlayStation pad input", "auto = VODKA picks; native = its own DualSense/DS4 reader; sdl = through SDL.", 's', "auto", &["auto", "native", "sdl"]),
    opt("dsTriggers", "DualSense adaptive triggers", "Only while a PlayStation pad is connected.", 'b', "on", ONOFF),
    opt("dsHaptics", "DualSense haptics", "Only while a PlayStation pad is connected.", 'b', "on", ONOFF),
    opt("dsTriggerStrength", "DualSense trigger strength", "How hard the adaptive triggers push back.", 's', "strong", &["strong", "medium", "weak", "off"]),
    opt("dsLightbar", "DualSense lightbar", "dynamic follows the game.", 's', "dynamic", &["dynamic", "off", "blue", "red", "amber", "magenta", "white"]),
];

/// launcher-config.json as JSON (vodka-launcher.exe may write a BOM).
fn vodka_json(text: &str) -> Result<serde_json::Value, serde_json::Error> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
}

fn vodka_entries(path: &Path) -> Vec<Entry> {
    let json: serde_json::Value = fs::read_to_string(path).ok().and_then(|t| vodka_json(&t).ok()).unwrap_or(serde_json::Value::Null);
    let launch = json.get("launch");
    // What VODKA 0.9.0 reads in place of an absent or older key (config.rs).
    let migrated = |key: &str| -> Option<String> {
        match key {
            // A config saved before 0.9.0 (no rainFixDefaultV090) gets Rain Fix on once.
            "rainFix" if json.get("rainFixDefaultV090").and_then(|v| v.as_bool()) != Some(true) => Some("on".into()),
            // dsInput replaced the dsPreferNative checkbox.
            "dsInput" if launch.and_then(|l| l.get("dsInput")).is_none() => {
                Some((if launch.and_then(|l| l.get("dsPreferNative")).and_then(|v| v.as_bool()) == Some(true) { "native" } else { "auto" }).into())
            }
            _ => None,
        }
    };
    VODKA_OPTIONS
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let value = if let Some(v) = migrated(o.key) { v } else { match launch.and_then(|l| l.get(o.key)) {
                Some(serde_json::Value::Bool(b)) => (if *b { "on" } else { "off" }).to_string(),
                Some(serde_json::Value::String(t)) => t.clone(),
                Some(serde_json::Value::Number(n)) => n.to_string(),
                Some(serde_json::Value::Null) => String::new(),
                _ => o.default.to_string(),
            } };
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
        .chain(vodka_other_options(launch))
        .collect()
}

/// Launch options Mist Launcher has no row for on purpose (its own mode and intro switch, or vodka-launcher.exe's own work).
const VODKA_ELSEWHERE: &[&str] = &["console", "skipIntro", "rt", "prepareMode", "autoMinimize", "autoRuntimes", "mfgUnlocker", "dsPreferNative"];
/// `line` of a launch option Mist Launcher does not know (from a newer VODKA): this plus its place in "launch".
const OTHER: usize = 1 << 29;

fn vodka_other(key: &str) -> bool {
    !VODKA_OPTIONS.iter().any(|o| o.key == key) && !VODKA_ELSEWHERE.contains(&key)
}

/// Options in launcher-config.json that this Mist Launcher does not describe (a newer VODKA's, set in its launcher):
/// listed with their value so they can be seen and changed. VODKA's own Play plan passes them to the game.
fn vodka_other_options(launch: Option<&serde_json::Value>) -> Vec<Entry> {
    let Some(map) = launch.and_then(|l| l.as_object()) else { return vec![] };
    map.iter()
        .enumerate()
        .filter(|(_, (k, v))| vodka_other(k) && !v.is_object() && !v.is_array())
        .map(|(i, (k, v))| {
            let mut title = String::new();
            for (n, ch) in k.chars().enumerate() {
                if n == 0 { title.extend(ch.to_uppercase()); } else if ch.is_ascii_uppercase() { title.push(' '); title.extend(ch.to_lowercase()); } else { title.push(ch); }
            }
            let (value, choices) = match v {
                serde_json::Value::Bool(b) => ((if *b { "on" } else { "off" }).to_string(), vec!["on".to_string(), "off".to_string()]),
                serde_json::Value::String(t) => (t.clone(), vec![]),
                serde_json::Value::Number(n) => (n.to_string(), vec![]),
                _ => (String::new(), vec![]),
            };
            Entry {
                section: "launch (newer VODKA options)".into(),
                key: k.clone(),
                value,
                title,
                desc: format!("\"{k}\" in launcher-config.json: an option this Mist Launcher does not describe yet, from a newer VODKA. VODKA's own Play plan passes it to the game; see VODKA's launcher for what it does."),
                exhaustive: !choices.is_empty(),
                choices,
                env: None,
                overridden_by: None,
                line: OTHER + i,
            }
        })
        .collect()
}

fn vodka_write(data: &Path, fork: &Fork, path: &Path, changes: &[Change]) -> Result<(), String> {
    let mut json: serde_json::Value = match fs::read_to_string(path) {
        Ok(t) => vodka_json(&t).map_err(|e| format!("launcher-config.json is not valid JSON: {e}"))?,
        Err(_) => serde_json::json!({}),
    };
    let root = json.as_object_mut().ok_or("launcher-config.json: not an object")?;
    // Rain Fix set here is a choice VODKA 0.9.0 keeps (it switches it on only in configs from before 0.9.0).
    if changes.iter().any(|c| c.key == "rainFix") {
        root.insert("rainFixDefaultV090".into(), serde_json::Value::Bool(true));
    }
    let launch = root.entry("launch").or_insert_with(|| serde_json::json!({})).as_object_mut().ok_or("launcher-config.json: launch is not an object")?;
    for c in changes {
        if c.line >= OTHER {
            // An option of a newer VODKA: keep the kind of value the file has.
            let old = launch.get(&c.key).filter(|_| vodka_other(&c.key)).ok_or("the option list changed: reload")?;
            let v = c.value.trim();
            let val = match old {
                serde_json::Value::Bool(_) => match v.to_ascii_lowercase().as_str() {
                    "on" | "true" | "1" => serde_json::Value::Bool(true),
                    "off" | "false" | "0" => serde_json::Value::Bool(false),
                    _ => return Err(format!("{}: on or off", c.key)),
                },
                serde_json::Value::Number(_) if v.is_empty() => serde_json::Value::Null,
                serde_json::Value::Number(_) => v.parse::<i64>().map(serde_json::Value::from).or_else(|_| v.parse::<f64>().map(serde_json::Value::from)).map_err(|_| format!("{}: a number", c.key))?,
                serde_json::Value::Null if v.is_empty() => serde_json::Value::Null,
                serde_json::Value::Null => v.parse::<i64>().map(serde_json::Value::from).unwrap_or_else(|_| serde_json::Value::String(v.to_string())),
                _ => serde_json::Value::String(v.to_string()),
            };
            launch.insert(c.key.clone(), val);
            continue;
        }
        let o = VODKA_OPTIONS.get(c.line).filter(|o| o.key == c.key).ok_or("the option list changed: reload")?;
        let v = c.value.trim();
        let val = match o.kind {
            'b' => match v.to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => serde_json::Value::Bool(true),
                "off" | "false" | "0" => serde_json::Value::Bool(false),
                _ => return Err(format!("{}: on or off", o.title)),
            },
            'i' => {
                if o.key == "subrenderWorkers" && (v.is_empty() || v.eq_ignore_ascii_case("auto") || v.eq_ignore_ascii_case("default")) {
                    serde_json::json!(0)
                } else if v.is_empty() || v.eq_ignore_ascii_case("default") {
                    serde_json::Value::Null
                } else {
                    let n: u64 = v.parse().map_err(|_| format!("{}: a whole number", o.title))?;
                    if o.key == "subrenderWorkers" && !(n == 0 || (5..=8).contains(&n)) { return Err("Recording threads: 0 (Auto) or 5 to 8".into()); }
                    if (o.key == "streamBudget" || o.key == "cardBudget") && n < 512 { return Err(format!("{}: at least 512 MB", o.title)); }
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

/// VODKA's settings.ini options (knowledge/vodka-settings.json, made from SETTINGS in VODKA's
/// crates/larp-game/src/settings.rs). A file written by an older VODKA lacks the newer ones: they are listed
/// at their default, and setting one adds it to the file the way VODKA's own launcher does.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VodkaSetting {
    key: String,
    page: String,
    label: String,
    about: String,
    choices: Vec<String>,
    when: String,
    env: Option<String>,
    at_launch: bool,
}

#[derive(Deserialize)]
struct VodkaSettings {
    settings: Vec<VodkaSetting>,
}

fn vodka_settings() -> &'static [VodkaSetting] {
    static S: OnceLock<Vec<VodkaSetting>> = OnceLock::new();
    S.get_or_init(|| serde_json::from_str::<VodkaSettings>(include_str!("../../knowledge/vodka-settings.json")).expect("vodka-settings.json").settings)
}

/// `line` of a settings.ini option not in the file yet: this plus its index in vodka_settings().
const ABSENT: usize = 1 << 30;

/// The comment VODKA writes above an option ("; Label. About" / "; Values: default, a, b. When. LARP_X wins over it.").
fn vodka_comment(s: &VodkaSetting, nl: &str) -> String {
    let wins = s.env.as_deref().map(|e| format!(" {e} wins over it.")).unwrap_or_default();
    format!("; {}. {}{nl}; Values: default, {}. {}{wins}", s.label, s.about, s.choices.join(", "), s.when)
}

/// settings.ini rows for a VODKA build: the file's own, with VODKA's text where the file has none, then every
/// option the file lacks.
fn vodka_settings_rows(entries: &mut Vec<Entry>) {
    for e in entries.iter_mut() {
        if let Some(s) = vodka_settings().iter().find(|s| s.key == e.key) {
            if e.desc.is_empty() && e.choices.is_empty() {
                e.title = s.label.clone();
                e.desc = format!("{} {}", s.about, s.when);
                e.choices = std::iter::once("default".to_string()).chain(s.choices.iter().cloned()).collect();
                e.exhaustive = true;
                e.env = s.env.clone();
            }
        }
    }
    for (i, s) in vodka_settings().iter().enumerate() {
        if s.at_launch || entries.iter().any(|e| e.key == s.key) {
            continue;
        }
        entries.push(Entry {
            section: s.page.clone(),
            key: s.key.clone(),
            value: "default".into(),
            title: s.label.clone(),
            desc: format!("{} {} Not in the file yet: it is added when you pick a value.", s.about, s.when),
            choices: std::iter::once("default".to_string()).chain(s.choices.iter().cloned()).collect(),
            exhaustive: true,
            env: s.env.clone(),
            overridden_by: None,
            line: ABSENT + i,
        });
    }
    // VODKA's order, so a missing option shows beside its neighbours.
    let rank = |k: &str| vodka_settings().iter().position(|s| s.key == k).unwrap_or(usize::MAX);
    entries.sort_by_key(|e| rank(&e.key));
    // Play always sets LARP_RAIN_FIX from the launch options, so the file's rain_fix does not count at start.
    for e in entries.iter_mut().filter(|e| e.key == "rain_fix") {
        e.overridden_by = Some("VODKA launch options: Rain Fix".into());
    }
}

/// Adds options that are not in settings.ini yet, each after the last option of its section (VODKA's own
/// launcher does the same), with VODKA's comment above it. `default` adds nothing.
fn vodka_add(lines: &mut Vec<String>, changes: &[&Change]) -> Result<(), String> {
    let cr = if lines.first().is_some_and(|l| l.ends_with('\r')) { "\r" } else { "" };
    let nl = if cr.is_empty() { "\n" } else { "\r\n" };
    for page in ["picture", "untested"] {
        let mut add = vec![];
        for c in changes {
            let s = vodka_settings().get(c.line - ABSENT).filter(|s| s.key == c.key && !s.at_launch).ok_or("the option list changed: reload")?;
            if s.page != page {
                continue;
            }
            let v = c.value.trim();
            if v.eq_ignore_ascii_case("default") || v.is_empty() {
                continue;
            }
            let v = s.choices.iter().find(|x| x.eq_ignore_ascii_case(v)).ok_or_else(|| format!("{}: pick one of default, {}", s.label, s.choices.join(", ")))?;
            if lines.iter().any(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == s.key)) {
                return Err("the file changed on disk: reload it".into());
            }
            add.push(format!("{cr}"));
            for l in vodka_comment(s, nl).split(nl) {
                add.push(format!("{l}{cr}"));
            }
            add.push(format!("{} = {v}{cr}", s.key));
        }
        if add.is_empty() {
            continue;
        }
        let header = format!("[{page}]");
        let start = lines.iter().rposition(|l| l.trim().eq_ignore_ascii_case(&header));
        match start {
            Some(start) => {
                let end = lines[start + 1..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |n| start + 1 + n);
                let after = (start + 1..end).rev().find(|&i| {
                    let t = lines[i].trim();
                    !t.is_empty() && !t.starts_with(';') && !t.starts_with('#') && t.contains('=')
                }).unwrap_or(start);
                lines.splice(after + 1..after + 1, add);
            }
            None => {
                // The file ends with "\n": its last piece is empty; keep it last.
                let at = if lines.last().is_some_and(|l| l.is_empty()) { lines.len() - 1 } else { lines.len() };
                let mut block = vec![format!("{cr}"), format!("{header}{cr}")];
                block.extend(add.into_iter().skip(1));
                lines.splice(at..at, block);
            }
        }
    }
    Ok(())
}

/// The VODKA version of Mist Launcher's lists (knowledge/vodka-settings.json).
fn vodka_known() -> (u32, u32, u32) {
    static V: OnceLock<(u32, u32, u32)> = OnceLock::new();
    *V.get_or_init(|| {
        let j: serde_json::Value = serde_json::from_str(include_str!("../../knowledge/vodka-settings.json")).expect("vodka-settings.json");
        version_in(j["vodka"].as_str().unwrap_or("0.0.0")).unwrap_or((0, 0, 0))
    })
}

/// The first x.y.z in `text` (after a "v" or on its own).
fn version_in(text: &str) -> Option<(u32, u32, u32)> {
    let b = text.as_bytes();
    (0..b.len()).filter(|&i| b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'v')).find_map(|i| {
        let rest: String = text[i..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let mut n = rest.trim_end_matches('.').split('.').map(|x| x.parse::<u32>().ok());
        Some((n.next()??, n.next()??, n.next()??))
    })
}

/// A notice for the labels when the build is a newer VODKA than Mist Launcher's lists.
fn vodka_newer(fork: &Fork) -> Option<String> {
    let text = fs::read_to_string(Path::new(&fork.path).join("BUILD.txt")).ok()?;
    let line = text.lines().find(|l| l.to_ascii_lowercase().contains("vodka")).unwrap_or(text.lines().next()?);
    let v = version_in(line)?;
    let k = vodka_known();
    (v > k).then(|| format!("VODKA {}.{}.{} is newer than Mist Launcher's list ({}.{}.{})", v.0, v.1, v.2, k.0, k.1, k.2))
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
                let note = vodka_newer(fork).map(|n| format!("{n}. Its newer launch options show at the end once set in vodka-launcher.exe, and VODKA's own Play plan passes them to the game."));
                return IniFile { id, label, exists: true, path: p.to_string_lossy().into_owned(), entries: vodka_entries(&p), note };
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
            let mut note = None;
            if id == "settings" && fork.family == "vodka" {
                vodka_settings_rows(&mut entries);
                note = vodka_newer(fork).map(|n| format!("{n}. Settings it added are listed here once the game has written them; until then set them in F10."));
            }
            IniFile { id, label, exists: p.is_file(), path: p.to_string_lossy().into_owned(), entries, note }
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
    let (added, changes): (Vec<&Change>, Vec<&Change>) = changes.iter().partition(|c| c.line >= ABSENT);
    if !added.is_empty() && !(file_id == "settings" && fork.family == "vodka") {
        return Err("the file changed on disk: reload it".into());
    }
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
    vodka_add(&mut lines, &added)?;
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
        // 0.9.0: 0 = Auto, the default; budgets below 512 MB are refused.
        assert_eq!(get(&now, "subrenderWorkers").value, "0");
        write(&data, &fork, VODKA_FILE, &[ch("subrenderWorkers", "6")]).unwrap();
        assert_eq!(get(&load(), "subrenderWorkers").value, "6");
        write(&data, &fork, VODKA_FILE, &[ch("subrenderWorkers", "0")]).unwrap();
        assert_eq!(get(&load(), "subrenderWorkers").value, "0");
        assert!(write(&data, &fork, VODKA_FILE, &[ch("cardBudget", "100")]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /// VODKA 0.9.0's migrations: Rain Fix on for a config from before 0.9.0, kept once set; dsInput from dsPreferNative.
    #[test]
    fn vodka_launch_options_follow_090_migrations() {
        let dir = std::env::temp_dir().join(format!("mist-vodka-mig-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let fork = bare(&dir, "vodka");
        let data = dir.join("appdata");
        let get = |k: &str| read(&fork).into_iter().find(|x| x.id == VODKA_FILE).unwrap().entries.into_iter().find(|e| e.key == k).unwrap();
        fs::write(dir.join("launcher-config.json"), "\u{feff}{\"launch\":{\"rainFix\":false,\"dsPreferNative\":true}}").unwrap();
        assert_eq!((get("rainFix").value.as_str(), get("dsInput").value.as_str()), ("on", "native"));
        let e = get("rainFix");
        write(&data, &fork, VODKA_FILE, &[Change { line: e.line, key: e.key, value: "off".into() }]).unwrap();
        assert_eq!(get("rainFix").value, "off");
        let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("launcher-config.json")).unwrap()).unwrap();
        assert_eq!((j["rainFixDefaultV090"].as_bool(), j["launch"]["rainFix"].as_bool()), (Some(true), Some(false)));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Options of a newer VODKA in launcher-config.json: listed at the end, changed keeping their kind of value.
    /// A build newer than Mist Launcher's lists gets a note; this one does not.
    #[test]
    fn vodka_newer_options_are_listed_and_noted() {
        let dir = std::env::temp_dir().join(format!("mist-vodka-new-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let fork = bare(&dir, "vodka");
        let data = dir.join("appdata");
        fs::write(dir.join("launcher-config.json"), r#"{"launch":{"console":"series-s","dlssPreset":"M","futureToggle":true,"futureLevel":3,"futureMode":"fast","futureList":[1]}}"#).unwrap();
        let load = || read(&fork).into_iter().find(|x| x.id == VODKA_FILE).unwrap();
        let f = load();
        assert!(f.note.is_none(), "no BUILD.txt");
        let others: Vec<_> = f.entries.iter().filter(|e| e.line >= OTHER).collect();
        assert_eq!(others.iter().map(|e| (e.key.as_str(), e.value.as_str())).collect::<Vec<_>>(), [("futureToggle", "on"), ("futureLevel", "3"), ("futureMode", "fast")]);
        assert_eq!((others[0].title.as_str(), others[0].exhaustive), ("Future toggle", true));
        assert!(!f.entries.iter().any(|e| e.key == "console"), "Mist's own mode");
        let ch = |k: &str, v: &str| { let e = f.entries.iter().find(|e| e.key == k).unwrap(); Change { line: e.line, key: e.key.clone(), value: v.into() } };
        write(&data, &fork, VODKA_FILE, &[ch("futureToggle", "off"), ch("futureLevel", "5"), ch("futureMode", "slow")]).unwrap();
        let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("launcher-config.json")).unwrap()).unwrap();
        assert_eq!((j["launch"]["futureToggle"].as_bool(), j["launch"]["futureLevel"].as_i64(), j["launch"]["futureMode"].as_str()), (Some(false), Some(5), Some("slow")));
        assert!(write(&data, &fork, VODKA_FILE, &[ch("futureLevel", "lots")]).is_err());
        assert!(write(&data, &fork, VODKA_FILE, &[Change { line: OTHER, key: "dlssPreset".into(), value: "Z".into() }]).is_err(), "known keys keep their checks");
        let k = vodka_known();
        fs::write(dir.join("BUILD.txt"), format!("skuza-oss/vodka v{}.{}.{} from its release page\r\n", k.0, k.1, k.2)).unwrap();
        assert!(load().note.is_none());
        fs::write(dir.join("BUILD.txt"), format!("skuza-oss/vodka v{}.{}.0 from its release page\r\n", k.0, k.1 + 1)).unwrap();
        assert!(load().note.unwrap().contains("is newer than Mist Launcher's list"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Reads a real VODKA build folder (with data\7952987A\settings.ini) and prints what the Game settings tab
    /// lists, changing nothing: `$env:MIST_VODKA_TEST_DIR = '<build folder>'; cargo test real_vodka -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_vodka_settings_tab() {
        let Ok(dir) = std::env::var("MIST_VODKA_TEST_DIR") else { return };
        let mut fork = bare(Path::new(&dir), "vodka");
        fork.data_dir = Some(Path::new(&dir).join("data").to_string_lossy().into());
        for f in read(&fork) {
            let added = f.entries.iter().filter(|e| e.line >= ABSENT).count();
            let other = f.entries.iter().filter(|e| (OTHER..ABSENT).contains(&e.line)).count();
            println!("{}: {} rows, {added} not in the file yet, {other} newer options, note {:?}", f.label, f.entries.len(), f.note);
            for e in f.entries.iter().filter(|e| f.id == VODKA_FILE || e.line >= ABSENT || e.overridden_by.is_some()) {
                println!("  [{}] {} = {} ({}){}", e.section, e.key, e.value, e.title, e.overridden_by.as_deref().map(|o| format!(" overridden by {o}")).unwrap_or_default());
            }
        }
    }

    #[test]
    fn versions_in_text() {
        assert_eq!(version_in("skuza-oss/vodka v0.9.0 from its release page"), Some((0, 9, 0)));
        assert_eq!(version_in("VODKA 0.10.2, built from source"), Some((0, 10, 2)));
        assert_eq!(version_in("x86-64-v3 build"), None);
        assert!(vodka_known() >= (0, 9, 0));
    }

    /// A settings.ini from an older VODKA: 0.9.0's options it lacks are listed, and picking one adds it
    /// to its section with VODKA's comment; nothing else in the file changes.
    #[test]
    fn vodka_settings_ini_lists_and_adds_090_options() {
        let dir = std::env::temp_dir().join(format!("mist-vodka-ini-{}", std::process::id()));
        let title = dir.join("data").join("7952987A");
        fs::create_dir_all(&title).unwrap();
        let mut fork = bare(&dir, "vodka");
        fork.data_dir = Some(dir.join("data").to_string_lossy().into());
        let old = "; header\r\n[picture]\r\n\r\n; Frame-rate cap. Frames a second.\r\n; Values: default, 20, 30. Takes effect at once. LARP_FRAME_RATE wins over it.\r\nframe_rate = 30\r\n\r\n; Untested.\r\n[untested]\r\n\r\n; Desired frame rate. x.\r\n; Values: default, 30. Takes effect at once.\r\ndesired_fps = 60\r\n";
        fs::write(title.join("settings.ini"), old).unwrap();
        let data = dir.join("appdata");
        let load = || read(&fork).into_iter().find(|x| x.id == "settings").unwrap();
        let file = load();
        let get = |f: &IniFile, k: &str| f.entries.iter().find(|e| e.key == k).cloned();
        assert_eq!(file.entries.len(), vodka_settings().iter().filter(|s| !s.at_launch).count());
        let fp = get(&file, "frame_pacing").unwrap();
        assert!(fp.line >= ABSENT && fp.value == "default" && fp.choices == ["default", "off", "on"] && fp.exhaustive && fp.section == "picture");
        assert_eq!(fp.env.as_deref(), Some("LARP_FRAME_PACING"));
        assert!(get(&file, "rain_fix").unwrap().overridden_by.is_some());
        assert!(get(&file, "resolution").is_none(), "given at launch, not in the file");
        // Order: VODKA's, so frame_pacing sits right after frame_rate.
        let keys: Vec<_> = file.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys.iter().position(|k| *k == "frame_pacing"), keys.iter().position(|k| *k == "frame_rate").map(|i| i + 1));
        let ch = |k: &str, v: &str| { let e = get(&file, k).unwrap(); Change { line: e.line, key: e.key, value: v.into() } };
        assert!(write(&data, &fork, "settings", &[ch("frame_pacing", "maybe")]).is_err());
        // default adds nothing.
        write(&data, &fork, "settings", &[ch("anisotropic_filtering", "default")]).unwrap();
        assert_eq!(fs::read_to_string(title.join("settings.ini")).unwrap(), old);
        write(&data, &fork, "settings", &[ch("frame_rate", "20"), ch("frame_pacing", "Off"), ch("left_stick_curve", get(&file, "left_stick_curve").unwrap().choices[1].as_str())]).unwrap();
        let text = fs::read_to_string(title.join("settings.ini")).unwrap();
        assert!(text.starts_with("; header\r\n[picture]\r\n\r\n; Frame-rate cap. Frames a second.\r\n; Values: default, 20, 30. Takes effect at once. LARP_FRAME_RATE wins over it.\r\nframe_rate = 20\r\n\r\n; Smooth frame pacing. "), "{text}");
        assert!(text.contains("LARP_FRAME_PACING wins over it.\r\nframe_pacing = off\r\n\r\n; Left stick curve. "), "{text}");
        assert!(text.contains("left_stick_curve = linear\r\n\r\n; Untested."), "{text}");
        assert!(!text.replace("\r\n", "").contains('\n'), "CRLF kept");
        let after = load();
        let fp = get(&after, "frame_pacing").unwrap();
        assert!(fp.line < ABSENT && fp.value == "off" && fp.title == "Smooth frame pacing" && fp.choices == ["default", "off", "on"]);
        assert_eq!(get(&after, "frame_rate").unwrap().value, "20");
        assert!(get(&after, "left_stick_curve").unwrap().line < ABSENT);
        // Added twice from a stale list: refused, the file is not doubled.
        assert!(write(&data, &fork, "settings", &[ch("frame_pacing", "on")]).is_err());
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
