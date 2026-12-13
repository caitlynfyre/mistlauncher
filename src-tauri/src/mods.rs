//! Mod manager: what mods a build has, switching them on and off, and copying them to another build.
//!
//! Off = moved to `mods-disabled\` in the build's folder, at the same relative path, so every
//! loader simply doesn't see it. Nothing is ever deleted; a file a copy replaces goes to
//! `mods-backup\<time>\` first. The caller checks that no game runs (see `main::mods_free`).
//!
//! What is known about the loaders:
//! - larp-based exes load `.dll` / `.asi` from `mods\` (their exe holds the text `_NO_MODS`).
//! - VISE (`xinput1_4.dll` + `vise_core.dll` beside the exe) loads `plugins\*.asi`, `scripts\*.luau`
//!   and the loose files in `mods\stream\`.

use crate::store::Fork;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const OFF_DIR: &str = "mods-disabled";
pub const BACKUP_DIR: &str = "mods-backup";
const PROXY: &str = "xinput1_4.dll";
const CORE: &str = "vise_core.dll";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mod {
    /// Path inside the build's folder while on, with forward slashes: `mods/x.dll`.
    pub id: String,
    pub name: String,
    /// native | plugin | script | stream | loader
    pub kind: String,
    pub enabled: bool,
    pub bytes: u64,
    /// Files and folders that belong to it, relative to the build's folder.
    pub companions: Vec<String>,
    /// Came with VISE itself.
    pub bundled: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModList {
    pub mods: Vec<Mod>,
    /// Loads .dll / .asi from mods\.
    pub native_loader: bool,
    /// VISE's version when it is installed (on or off).
    pub vise: Option<String>,
    /// Why nothing can be changed now.
    pub locked: Option<String>,
}

/// The folder of the game's exe, relative to the build.
fn exe_rel(fork: &Fork) -> PathBuf {
    let root = Path::new(&fork.path);
    match fork.family.as_str() {
        "vodka" => PathBuf::new(),
        "larp" | "gimzzy" | "dilih" | "clancy" => "bin".into(),
        "darner" => PathBuf::from("target").join("release"),
        _ if has_exe(&root.join("bin")) => "bin".into(),
        _ => PathBuf::new(),
    }
}

fn has_exe(dir: &Path) -> bool {
    files(dir).iter().any(|p| ext(p) == "exe")
}

/// The exe that runs the game.
pub fn game_exe(fork: &Fork) -> Option<PathBuf> {
    let dir = Path::new(&fork.path).join(exe_rel(fork));
    let known = match fork.family.as_str() {
        "vodka" => "vodka.exe",
        "darner" => "darner.exe",
        "clancy" => "clancy.exe",
        "larp" | "gimzzy" | "dilih" => "larp.exe",
        _ => "",
    };
    if !known.is_empty() {
        return Some(dir.join(known)).filter(|p| p.is_file());
    }
    files(&dir)
        .into_iter()
        .filter(|p| ext(p) == "exe" && !stem(p).to_lowercase().contains("launcher"))
        .max_by_key(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

fn dirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase()
}

fn stem(p: &Path) -> String {
    p.file_stem().and_then(|e| e.to_str()).unwrap_or_default().to_string()
}

fn file_name(p: &Path) -> String {
    p.file_name().and_then(|e| e.to_str()).unwrap_or_default().to_string()
}

fn rel_id(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

fn size(p: &Path) -> u64 {
    if p.is_file() {
        return fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    }
    fs::read_dir(p).into_iter().flatten().flatten().map(|e| size(&e.path())).sum()
}

fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && bytes.windows(needle.len()).any(|w| w == needle)
}

fn holds_text(bytes: &[u8], text: &str) -> bool {
    let wide: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    holds(bytes, text.as_bytes()) || holds(bytes, &wide)
}

/// Does this exe load `.dll` / `.asi` mods by itself? Remembered per exe: they are tens of MB.
fn loads_native(exe: &Path) -> bool {
    type Seen = HashMap<PathBuf, (u64, Option<SystemTime>, bool)>;
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let Ok(m) = fs::metadata(exe) else { return false };
    let key = (m.len(), m.modified().ok());
    let mut seen = SEEN.lock().unwrap();
    let map = seen.get_or_insert_with(HashMap::new);
    if let Some((l, t, r)) = map.get(exe) {
        if (*l, *t) == key {
            return *r;
        }
    }
    let r = fs::read(exe).is_ok_and(|b| holds(&b, b"_NO_MODS"));
    map.insert(exe.to_path_buf(), (key.0, key.1, r));
    r
}

struct Bundle {
    version: String,
    plugins: Vec<String>,
}

fn bundle(exe_dir: &Path) -> Bundle {
    let v: serde_json::Value = fs::read_to_string(exe_dir.join("vise-bundle.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let plugins = v["bundled_plugins"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(|p| p.rsplit('/').next().unwrap_or(p).to_lowercase()).collect();
    Bundle { version: v["version"].as_str().unwrap_or("installed").to_string(), plugins }
}

/// Files and folders beside a mod that belong to it: same name with another ending (`x.ini`),
/// `x_*`, and folders named like it or named inside its code.
fn companions(root: &Path, main: &Path, beside: &Path, all_stems: &[String]) -> Vec<String> {
    let s = stem(main).to_lowercase();
    let mut out = vec![];
    for f in files(beside) {
        let n = file_name(&f).to_lowercase();
        let mine = n.strip_prefix(&s).is_some_and(|r| r.starts_with('.') || r.starts_with('_'));
        // `x_y.asi`'s files are its own, not `x.asi`'s.
        let closer = all_stems.iter().any(|o| o.len() > s.len() && n.strip_prefix(o.as_str()).is_some_and(|r| r.starts_with('.') || r.starts_with('_')));
        let junk = [".log", ".pdb", ".off"].iter().any(|x| n.ends_with(x)) || n.contains(".old");
        if mine && !closer && !junk && !["dll", "asi", "luau"].contains(&ext(&f).as_str()) {
            out.push(f);
        }
    }
    let mut code: Option<Vec<u8>> = None;
    for d in dirs(beside) {
        let n = file_name(&d);
        let low = n.to_lowercase();
        if ["stream", "lib", "examples"].contains(&low.as_str()) {
            continue;
        }
        let named = low == s || low.strip_prefix(&s).is_some_and(|r| r.starts_with('_'));
        let inside = !named && n.len() >= 4 && !all_stems.contains(&low) && holds_text(code.get_or_insert_with(|| fs::read(main).unwrap_or_default()), &n);
        if named || inside {
            out.push(d);
        }
    }
    out.iter().filter_map(|p| p.strip_prefix(root).ok()).map(rel_id).collect()
}

fn scan(fork: &Fork) -> Vec<Mod> {
    let root = PathBuf::from(&fork.path);
    let ex = exe_rel(fork);
    let exe_dir = root.join(&ex);
    let off = root.join(OFF_DIR);
    let vise = exe_dir.join(CORE).is_file();
    let parts = bundle(&exe_dir);
    let mut out: Vec<Mod> = vec![];

    let mut places: Vec<(PathBuf, &str, Vec<&str>)> = vec![("mods".into(), "native", vec!["dll", "asi"])];
    if ex != Path::new("") {
        places.push((ex.join("mods"), "native", vec!["dll", "asi"]));
    }
    if vise {
        places.push((ex.join("plugins"), "plugin", vec!["asi"]));
        places.push((ex.join("scripts"), "script", vec!["luau"]));
    }
    for (rel, kind, exts) in places {
        let live = root.join(&rel);
        // `x.asi.off`: how some players switch a mod off by hand.
        let hand_off: Vec<PathBuf> = files(&live).into_iter().filter(|p| ext(p) == "off" && exts.contains(&ext(Path::new(&stem(p))).as_str()) && !p.with_extension("").exists()).collect();
        let on: Vec<PathBuf> = files(&live).into_iter().filter(|p| exts.contains(&ext(p).as_str())).collect();
        let parked: Vec<PathBuf> = files(&off.join(&rel)).into_iter().filter(|p| exts.contains(&ext(p).as_str())).collect();
        let stems: Vec<String> = on.iter().chain(&parked).map(|p| stem(p).to_lowercase()).collect();
        for (p, enabled) in on.into_iter().map(|p| (p, true)).chain(parked.into_iter().map(|p| (p, false))).chain(hand_off.into_iter().map(|p| (p, false))) {
            let name = file_name(&p).trim_end_matches(".off").to_string();
            let id = rel_id(&rel.join(&name));
            if out.iter().any(|m| m.id == id) {
                continue; // both on and parked: the live one counts
            }
            let comp = if kind == "script" { vec![] } else { companions(&root, &p, &live, &stems) };
            out.push(Mod {
                bytes: size(&p) + comp.iter().map(|c| size(&root.join(c))).sum::<u64>(),
                bundled: kind == "plugin" && parts.plugins.contains(&name.to_lowercase()),
                name: stem(Path::new(&name)),
                id,
                kind: kind.into(),
                enabled,
                companions: comp,
            });
        }
        if kind == "native" {
            let s = rel.join("stream");
            for (base, enabled) in [(root.join(&s), true), (off.join(&s), false)] {
                for d in dirs(&base) {
                    let id = rel_id(&s.join(file_name(&d)));
                    if !out.iter().any(|m| m.id == id) {
                        out.push(Mod { id, name: file_name(&d), kind: "stream".into(), enabled, bytes: size(&d), companions: vec![], bundled: false });
                    }
                }
            }
        }
    }
    if vise {
        let rel = ex.join(PROXY);
        let (on, parked) = (root.join(&rel).is_file(), off.join(&rel).is_file());
        if on || parked {
            out.insert(0, Mod { id: rel_id(&rel), name: "VISE".into(), kind: "loader".into(), enabled: on, bytes: size(&exe_dir.join(CORE)), companions: vec![], bundled: false });
        }
    }
    out
}

pub fn list(fork: &Fork, locked: Option<String>) -> ModList {
    let dir = Path::new(&fork.path).join(exe_rel(fork));
    ModList {
        mods: scan(fork),
        native_loader: game_exe(fork).is_some_and(|e| loads_native(&e)),
        vise: dir.join(CORE).is_file().then(|| bundle(&dir).version),
        locked,
    }
}

/// The ids that are on, for reports.
pub fn enabled_names(fork: &Fork) -> Vec<String> {
    scan(fork).into_iter().filter(|m| m.enabled).map(|m| m.id).collect()
}

fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(p) = to.parent() {
        fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    fs::rename(from, to).map_err(|e| format!("{}: {e}", from.display()))
}

pub fn set_enabled(fork: &Fork, id: &str, on: bool) -> Result<(), String> {
    // Only ids the scan itself made are used as paths.
    let m = scan(fork).into_iter().find(|m| m.id == id).ok_or("no such mod")?;
    if m.enabled == on {
        return Ok(());
    }
    let root = Path::new(&fork.path);
    let rel: PathBuf = m.id.split('/').collect();
    let (live, parked) = (root.join(&rel), root.join(OFF_DIR).join(&rel));
    if on {
        let hand = PathBuf::from(format!("{}.off", live.display()));
        let from = if parked.exists() { parked } else { hand };
        if live.exists() {
            return Err(format!("{} is already there", m.id));
        }
        move_file(&from, &live)
    } else {
        if parked.exists() {
            // An older copy of the same mod from an earlier switch-off: keep it too.
            let aside = root.join(BACKUP_DIR).join(stamp()).join(&rel);
            move_file(&parked, &aside)?;
        }
        move_file(&live, &parked)
    }
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fit {
    pub id: String,
    /// ready | adds-vise | blocked
    pub status: String,
    pub text: String,
}

/// Can these mods work in that build? Says what the loaders allow; whether a mod likes a build's
/// version is something only its author knows.
pub fn fits(from: &Fork, to: &Fork) -> Vec<Fit> {
    let there = list(to, None);
    let dir = Path::new(&to.path).join(exe_rel(to));
    let here = list(from, None);
    let foreign = there.vise.is_none() && dir.join(PROXY).is_file();
    scan(from)
        .into_iter()
        .map(|m| {
            let fit = |status: &str, text: &str| Fit { id: m.id.clone(), status: status.into(), text: text.into() };
            let exists = there.mods.iter().any(|x| x.name.eq_ignore_ascii_case(&m.name) && x.kind == m.kind);
            let ready = if exists { "Already there: replaced, the old one is backed up" } else { "Ready" };
            match m.kind.as_str() {
                "native" if there.native_loader => fit("ready", ready),
                "native" if there.vise.is_some() && m.id.ends_with(".asi") => fit("ready", if exists { ready } else { "Ready: VISE loads it there" }),
                "native" => fit("blocked", "That build has no mod loader for .dll files"),
                _ if there.vise.is_some() => fit("ready", ready),
                _ if foreign => fit("blocked", "Another xinput1_4.dll is in use there, so VISE can't be added"),
                _ if here.vise.is_some() => fit("adds-vise", "VISE is copied along: this mod needs it"),
                _ => fit("blocked", "Needs VISE, which neither build has"),
            }
        })
        .collect()
}

/// Copies one file or folder; a file it replaces is kept under `mods-backup\<stamp>\`.
fn copy_in(src: &Path, to_root: &Path, rel: &Path, stamp: &str, keep_settings: bool, log: &mut Vec<String>) -> Result<(), String> {
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("{}: not a path inside the build", rel.display()));
    }
    if src.is_dir() {
        for e in fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?.flatten() {
            copy_in(&e.path(), to_root, &rel.join(e.file_name()), stamp, keep_settings, log)?;
        }
        return Ok(());
    }
    let dst = to_root.join(rel);
    if dst == src {
        return Ok(()); // picked from its own folder: copying onto itself would empty it
    }
    if dst.is_file() {
        // The other build's own settings for a mod win over the ones copied.
        if keep_settings && ["ini", "json", "txt", "toml"].contains(&ext(&dst).as_str()) {
            log.push(format!("kept {}", rel_id(rel)));
            return Ok(());
        }
        let b = to_root.join(BACKUP_DIR).join(stamp).join(rel);
        fs::create_dir_all(b.parent().unwrap_or(to_root)).map_err(|e| e.to_string())?;
        fs::copy(&dst, &b).map_err(|e| format!("backing up {}: {e}", rel_id(rel)))?;
    }
    fs::create_dir_all(dst.parent().unwrap_or(to_root)).map_err(|e| e.to_string())?;
    fs::copy(src, &dst).map_err(|e| format!("{}: {e}", rel_id(rel)))?;
    Ok(())
}

/// Copies mods to another build. Returns one line per mod and per file that was kept.
pub fn transfer(from: &Fork, to: &Fork, ids: &[String]) -> Result<Vec<String>, String> {
    if from.id == to.id {
        return Err("pick another build".into());
    }
    let fit = fits(from, to);
    let mods: Vec<Mod> = scan(from).into_iter().filter(|m| ids.contains(&m.id)).collect();
    if mods.is_empty() {
        return Err("pick at least one mod".into());
    }
    if let Some(f) = fit.iter().find(|f| f.status == "blocked" && ids.contains(&f.id)) {
        return Err(format!("{}: {}", f.id, f.text));
    }
    let (a, b) = (PathBuf::from(&from.path), PathBuf::from(&to.path));
    let (ax, bx) = (exe_rel(from), exe_rel(to));
    let there = list(to, None);
    let stamp = stamp();
    let mut log = vec![];

    let needs_vise = there.vise.is_none() && mods.iter().any(|m| m.kind != "native" || (!there.native_loader && m.kind == "native"));
    if needs_vise {
        let src = a.join(&ax);
        let mut names = vec![CORE.to_string(), "vise.ini".into(), "vise-bundle.json".into()];
        names.extend(bundle(&src).plugins.iter().map(|p| format!("plugins/{p}")));
        for n in names {
            let rel: PathBuf = n.split('/').collect();
            let p = if src.join(&rel).exists() { src.join(&rel) } else { a.join(OFF_DIR).join(&ax).join(&rel) };
            if p.is_file() {
                copy_in(&p, &b, &bx.join(&rel), &stamp, true, &mut log)?;
            }
        }
        let proxy = [a.join(&ax).join(PROXY), a.join(OFF_DIR).join(&ax).join(PROXY)].into_iter().find(|p| p.is_file()).ok_or("VISE's xinput1_4.dll is missing")?;
        copy_in(&proxy, &b, &bx.join(PROXY), &stamp, false, &mut log)?;
        log.push(format!("VISE {} added", bundle(&src).version));
    }
    for m in &mods {
        if m.kind == "loader" {
            if !needs_vise {
                log.push("VISE is already there: left as it is".into());
            }
            continue;
        }
        let rel: PathBuf = m.id.split('/').collect();
        let name = rel.file_name().map(PathBuf::from).unwrap_or_default();
        let main = [a.join(&rel), a.join(OFF_DIR).join(&rel), PathBuf::from(format!("{}.off", a.join(&rel).display()))].into_iter().find(|p| p.exists()).ok_or_else(|| format!("{} is gone", m.id))?;
        let dir = match m.kind.as_str() {
            "plugin" => bx.join("plugins"),
            "script" => bx.join("scripts"),
            "stream" => bx.join("mods").join("stream"),
            _ if there.native_loader => "mods".into(),
            _ => bx.join("plugins"),
        };
        // A copy switched off over there would come back as a second one.
        let parked = b.join(OFF_DIR).join(&dir).join(&name);
        if parked.exists() {
            move_file(&parked, &b.join(BACKUP_DIR).join(&stamp).join(OFF_DIR).join(&dir).join(&name))?;
        }
        copy_in(&main, &b, &dir.join(&name), &stamp, false, &mut log)?;
        let beside = rel.parent().unwrap_or(Path::new(""));
        for c in &m.companions {
            let c: PathBuf = c.split('/').collect();
            let tail = c.strip_prefix(beside).unwrap_or(&c);
            copy_in(&a.join(&c), &b, &dir.join(tail), &stamp, true, &mut log)?;
        }
        if m.kind == "script" && a.join(&ax).join("scripts").join("lib").is_dir() {
            copy_in(&a.join(&ax).join("scripts").join("lib"), &b, &dir.join("lib"), &stamp, false, &mut log)?;
        }
        log.push(format!("{} copied", m.name));
    }
    if b.join(BACKUP_DIR).join(&stamp).is_dir() {
        log.push(format!("replaced files are in {BACKUP_DIR}\\{stamp}"));
    }
    Ok(log)
}

/// Puts mod files the player picked into the folder their loader reads.
pub fn install(fork: &Fork, paths: &[String]) -> Result<Vec<String>, String> {
    let l = list(fork, None);
    let root = PathBuf::from(&fork.path);
    let ex = exe_rel(fork);
    let stamp = stamp();
    let mut log = vec![];
    for p in paths {
        let p = PathBuf::from(p);
        if !p.is_file() {
            return Err(format!("{} is not a file", p.display()));
        }
        let dir: PathBuf = match ext(&p).as_str() {
            "luau" if l.vise.is_some() => ex.join("scripts"),
            "asi" if l.vise.is_some() => ex.join("plugins"),
            "dll" | "asi" if l.native_loader => "mods".into(),
            "luau" => return Err("Luau scripts need VISE in this build: copy VISE from another build first".into()),
            "dll" | "asi" => return Err("this build has no mod loader for that file".into()),
            "ini" => {
                // Settings go beside the mod of the same name.
                let s = stem(&p);
                match l.mods.iter().find(|m| m.name.eq_ignore_ascii_case(&s)) {
                    Some(m) => m.id.split('/').collect::<PathBuf>().parent().map(PathBuf::from).unwrap_or_default(),
                    None => return Err(format!("add {s} itself first, then its .ini")),
                }
            }
            _ => return Err("pick a .dll, .asi, .luau or .ini file (unpack a zip first)".into()),
        };
        copy_in(&p, &root, &dir.join(file_name(&p)), &stamp, false, &mut log)?;
        log.push(format!("{} added to {}", file_name(&p), rel_id(&dir)));
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(name: &str, family: &str, exe: &str, native: bool) -> Fork {
        let d = std::env::temp_dir().join(format!("mist-mods-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        put(&d, exe, if native { "xx LARP_NO_MODS xx" } else { "plain" });
        Fork {
            id: name.into(), name: name.into(), path: d.to_string_lossy().into(), family: family.into(), version: None, modes: vec![], default_mode: String::new(),
            log_path: None, data_dir: None, game_dir: None, icon: None, background: None, playtime_secs: 0, last_played: None, added: 0, favorite: false,
            intro: false, placeholder: None, save_separate: false, source: None, pinned: false,
        }
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn read(f: &Fork, rel: &str) -> Option<String> {
        fs::read_to_string(Path::new(&f.path).join(rel)).ok()
    }

    fn with_mods(f: &Fork) {
        let r = Path::new(&f.path);
        put(r, "mods/cars.dll", "reads the garage folder");
        put(r, "mods/cars.ini", "from=a");
        put(r, "mods/cars.log", "noise");
        put(r, "mods/garage/one.bin", "1");
        put(r, "mods/unrelated/two.bin", "2");
        put(r, "bin/xinput1_4.dll", "proxy");
        put(r, "bin/vise_core.dll", "core");
        put(r, "bin/vise.ini", "v");
        put(r, "bin/vise-bundle.json", r#"{"version":"0.3.2","bundled_plugins":["plugins/vise-menu.asi"]}"#);
        put(r, "bin/plugins/vise-menu.asi", "menu");
        put(r, "bin/plugins/skate.asi", "s");
        put(r, "bin/plugins/skate.ini", "s=1");
        put(r, "bin/plugins/skate_pro.asi", "p");
        put(r, "bin/plugins/skate_pro.ini", "p=1");
        put(r, "bin/scripts/hello.luau", "print()");
        put(r, "bin/mods/stream/board/x.ydr", "x");
    }

    #[test]
    fn lists_switches_and_copies() {
        let a = build("a", "larp", "bin/larp.exe", true);
        let b = build("b", "vodka", "vodka.exe", true);
        with_mods(&a);
        let l = list(&a, None);
        let ids: Vec<&str> = l.mods.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["bin/xinput1_4.dll", "mods/cars.dll", "bin/mods/stream/board", "bin/plugins/skate.asi", "bin/plugins/skate_pro.asi", "bin/plugins/vise-menu.asi", "bin/scripts/hello.luau"]);
        assert!(l.native_loader && l.vise.as_deref() == Some("0.3.2"));
        let cars = l.mods.iter().find(|m| m.name == "cars").unwrap();
        assert_eq!(cars.companions, ["mods/cars.ini", "mods/garage"], "its settings and the folder its code names, not the log or a stranger's folder");
        assert_eq!(l.mods.iter().find(|m| m.name == "skate").unwrap().companions, ["bin/plugins/skate.ini"]);

        // Off and on again.
        set_enabled(&a, "mods/cars.dll", false).unwrap();
        assert!(read(&a, "mods/cars.dll").is_none() && read(&a, "mods-disabled/mods/cars.dll").is_some() && read(&a, "mods/cars.ini").is_some());
        assert!(!scan(&a).iter().find(|m| m.name == "cars").unwrap().enabled);
        set_enabled(&a, "mods/cars.dll", true).unwrap();
        assert!(read(&a, "mods/cars.dll").is_some());
        assert!(set_enabled(&a, "../x.dll", false).is_err(), "only mods the scan found");

        // To a build with another layout, without VISE: the loader comes along.
        assert!(fits(&a, &b).iter().any(|f| f.id == "bin/plugins/skate.asi" && f.status == "adds-vise"));
        put(Path::new(&b.path), "mods/cars.ini", "from=b");
        put(Path::new(&b.path), "mods/cars.dll", "older");
        transfer(&a, &b, &["mods/cars.dll".into(), "bin/plugins/skate.asi".into(), "bin/mods/stream/board".into()]).unwrap();
        assert_eq!(read(&b, "mods/cars.ini").as_deref(), Some("from=b"), "the build's own settings stay");
        assert!(read(&b, "mods/cars.dll").unwrap().contains("garage") && read(&b, "mods/garage/one.bin").is_some());
        assert!(read(&b, "xinput1_4.dll").is_some() && read(&b, "plugins/vise-menu.asi").is_some() && read(&b, "plugins/skate.ini").is_some());
        assert!(read(&b, "plugins/skate_pro.asi").is_none() && read(&b, "mods/stream/board/x.ydr").is_some());
        let kept = fs::read_dir(Path::new(&b.path).join(BACKUP_DIR)).unwrap().flatten().next().unwrap().path();
        assert_eq!(fs::read_to_string(kept.join("mods/cars.dll")).unwrap(), "older");

        for f in [&a, &b] {
            let _ = fs::remove_dir_all(&f.path);
        }
    }

    #[test]
    fn says_no_where_it_cannot_work() {
        let a = build("c", "larp", "bin/larp.exe", true);
        let b = build("d", "darner", "target/release/darner.exe", false);
        with_mods(&a);
        let f = fits(&a, &b);
        assert_eq!(f.iter().find(|f| f.id == "mods/cars.dll").unwrap().status, "blocked");
        assert!(transfer(&a, &b, &["mods/cars.dll".into()]).is_err());
        put(Path::new(&b.path), "target/release/xinput1_4.dll", "someone else's");
        assert_eq!(fits(&a, &b).iter().find(|f| f.id == "bin/scripts/hello.luau").unwrap().status, "blocked");
        assert!(install(&b, &[Path::new(&a.path).join("mods/cars.dll").to_string_lossy().into()]).is_err());
        for f in [&a, &b] {
            let _ = fs::remove_dir_all(&f.path);
        }
    }
}
