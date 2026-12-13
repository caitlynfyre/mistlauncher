//! Works out what a fork folder is and how to start it, from the files in it.
//!
//! - larp / CNF family: `series-s.cmd` / `series-x.cmd` calling `bin\launch.ps1`; log `logs\play.log`.
//! - Gimzzy: the same, plus `COPYRIGHT-GIMZZY.txt`; saves and logs in `%APPDATA%\<name>` as launch.ps1 says.
//! - Darner: `Play-*.cmd` beside `Cargo.toml`; logs in `%LOCALAPPDATA%\darner\logs`.
//! - Anything else: every `.cmd` / `.bat` at the top, or else every `.exe`.

use crate::store::{Fork, Mode};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub fork: Fork,
    /// What was found, for the add dialog.
    pub found: Vec<String>,
    /// Problems worth fixing before playing.
    pub warnings: Vec<String>,
}

fn read_text(p: &Path) -> Option<String> {
    let bytes = fs::read(p).ok()?;
    let t = String::from_utf8_lossy(&bytes).into_owned();
    Some(t.trim_start_matches('\u{feff}').to_string())
}

/// `key = value` from a commented ini (the value up to the end of the line).
pub fn ini_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let l = l.trim();
        if l.starts_with(';') || l.starts_with('#') {
            return None;
        }
        let (k, v) = l.split_once('=')?;
        (k.trim().eq_ignore_ascii_case(key)).then(|| v.trim().to_string())
    })
}

fn first_line(p: &Path) -> Option<String> {
    let t = read_text(p)?;
    let l = t.lines().map(str::trim).find(|l| !l.is_empty())?.to_string();
    Some(if l.chars().count() > 140 { l.chars().take(140).collect::<String>() + "…" } else { l })
}

fn git_branch(dir: &Path) -> Option<String> {
    let head = read_text(&dir.join(".git").join("HEAD"))?;
    head.trim().strip_prefix("ref: refs/heads/").map(|b| format!("branch {b}"))
}

/// The first `'...'` after `Join-Path $env:APPDATA` in a launch script: Gimzzy's home folder name.
fn appdata_home(launch: &str) -> Option<String> {
    for line in launch.lines() {
        let l = line.trim();
        if l.starts_with('#') {
            continue;
        }
        if let Some(i) = l.find("Join-Path $env:APPDATA '") {
            let rest = &l[i + "Join-Path $env:APPDATA '".len()..];
            let name = rest.split('\'').next()?;
            // cache-dir.txt style paths point at a file, not the home folder.
            if !name.is_empty() && !name.contains('.') {
                return Some(name.split('\\').next().unwrap_or(name).to_string());
            }
        }
    }
    None
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn mode(id: &str, label: &str, script: &str, hint: &str) -> Mode {
    Mode { id: id.into(), label: label.into(), script: script.into(), hint: hint.into() }
}

fn top_files(dir: &Path, exts: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            let low = n.to_ascii_lowercase();
            exts.iter().any(|x| low.ends_with(x))
        })
        .collect();
    v.sort_by_key(|n| n.to_ascii_lowercase());
    v
}

fn pretty(stem: &str) -> String {
    let s = stem.replace(['-', '_'], " ").trim().to_string();
    // FACES FIX -> Faces Fix (keep short tokens like 8GB as written).
    if s.chars().filter(|c| c.is_alphabetic()).count() > 4 && !s.chars().any(|c| c.is_lowercase()) {
        s.split(' ')
            .map(|w| if w.chars().any(|c| c.is_ascii_digit()) || w.len() <= 2 { w.to_string() } else { w[..1].to_string() + &w[1..].to_lowercase() })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        s
    }
}

pub fn detect(path: &str) -> Result<Detected, String> {
    let dir = PathBuf::from(path.trim().trim_matches('"'));
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or("Build").to_string();
    let mut found = vec![];
    let mut warnings = vec![];
    let has = |n: &str| dir.join(n).exists();

    let mut family = "generic";
    let mut modes = vec![];
    let mut log_path: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut game_dir: Option<String> = None;
    let mut version = None;

    // A VODKA release folder has no .cmd files of its own: Mist Launcher writes series-s/x.cmd and
    // launch-vodka.ps1 beside vodka.exe before each start (runner::deploy_vodka).
    if has("bin/clancy.exe") {
        family = "clancy";
        modes.push(mode("configured", "Configured profile", "configured.cmd", "Use the console profile in Clancy launch settings"));
        modes.push(mode("series-s", "Series S", "series-s.cmd", "Lower fidelity · lighter on the GPU"));
        modes.push(mode("series-x", "Series X", "series-x.cmd", "Full fidelity"));
        log_path = Some(dir.join("logs").join("play.log"));
        data_dir = Some(dir.join("data"));
        game_dir = read_text(&dir.join("launcher.ini")).and_then(|t| ini_value(&t, "game_dir"));
        version = first_line(&dir.join("VERSION"));
        found.push("Clancy (direct runtime launch with headless settings export)".into());
        if !has("Clancy Launcher.exe") { warnings.push("Clancy Launcher.exe is needed for its headless settings export".into()); }
    } else if has("series-s.cmd") || has("series-x.cmd") || has("vodka.exe") {
        let launch = read_text(&dir.join("bin").join("launch.ps1")).unwrap_or_default();
        // larp-dilih (DropItLikeItsHot): ships its own GUI launcher (larp-launcher.exe) beside the scripts.
        let dilih = has("larp-launcher.exe")
            || read_text(&dir.join("BUILD.txt")).is_some_and(|t| t.to_ascii_lowercase().contains("larp-dilih"));
        // VODKA (skuza-oss/vodka): vodka.exe at the package root, its own GUI launcher beside it.
        let vodka = has("vodka.exe");
        family = if vodka {
            "vodka"
        } else if dilih {
            "dilih"
        } else if has("COPYRIGHT-GIMZZY.txt") || launch.contains("GIMZZY") {
            "gimzzy"
        } else {
            "larp"
        };
        if has("series-s.cmd") || vodka {
            modes.push(mode("series-s", "Series S", "series-s.cmd", "Lower fidelity · lighter on the GPU"));
        }
        if has("series-x.cmd") || vodka {
            modes.push(mode("series-x", "Series X", "series-x.cmd", "Full fidelity"));
        }
        found.push(format!(
            "{} launcher ({} mode{})",
            match family {
                "gimzzy" => "Gimzzy",
                "dilih" => "larp-dilih (started natively, with the settings of its own launcher)",
                "vodka" => "VODKA (started natively, like vodka-launcher.exe's Play)",
                _ => "larp / CNF",
            },
            modes.len(),
            if modes.len() == 1 { "" } else { "s" }
        ));
        if family == "vodka" {
            if !has("shader-replace") {
                warnings.push("shader-replace is missing beside vodka.exe: the build will not start".into());
            }
        } else if !has("bin/larp.exe") {
            warnings.push("bin\\larp.exe is missing: the build will not start".into());
        }
        match appdata_home(&launch) {
            Some(home) => {
                let appdata = PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join(&home);
                found.push(format!("saves and logs in %APPDATA%\\{home}"));
                log_path = Some(appdata.join("logs").join("play.log"));
                data_dir = Some(appdata.join("data"));
            }
            None => {
                log_path = Some(dir.join("logs").join("play.log"));
                data_dir = Some(dir.join("data"));
            }
        }
        let opts = read_text(&dir.join("options.ini")).unwrap_or_default();
        game_dir = ini_value(&opts, "game_dir")
            .filter(|s| !s.is_empty())
            .or_else(|| read_text(&dir.join("game-dir.txt")).map(|t| t.trim().to_string()).filter(|s| !s.is_empty()));
        version = first_line(&dir.join("BUILD.txt"));
    } else {
        let plays: Vec<String> = top_files(&dir, &[".cmd"])
            .into_iter()
            .filter(|n| n.to_ascii_lowercase().starts_with("play"))
            .collect();
        let cargo = read_text(&dir.join("Cargo.toml")).unwrap_or_default();
        if !plays.is_empty() && (cargo.contains("darner") || folder.to_ascii_lowercase().contains("darner")) {
            family = "darner";
            for p in &plays {
                let stem = p.trim_end_matches(".cmd").trim_end_matches(".CMD");
                let rest = match stem.get(..5) {
                    Some(p) if p.eq_ignore_ascii_case("play-") || p.eq_ignore_ascii_case("play_") => &stem[5..],
                    _ => stem,
                };
                let label = pretty(rest);
                let label = if label.is_empty() || label.eq_ignore_ascii_case("play") { "Play".to_string() } else { label };
                modes.push(mode(&slug(stem), &label, p, "Series S"));
            }
            found.push(format!("Darner ({} launch scripts)", modes.len()));
            let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("darner");
            log_path = Some(local.join("logs"));
            data_dir = Some(local.join("data"));
            version = git_branch(&dir);
            if !has("target/release/darner.exe") {
                warnings.push("target\\release\\darner.exe is missing: build Darner first".into());
            }
        } else {
            let scripts = top_files(&dir, &[".cmd", ".bat"]);
            let picks = if scripts.is_empty() { top_files(&dir, &[".exe"]) } else { scripts };
            for p in &picks {
                let stem = p.rsplit_once('.').map(|(s, _)| s).unwrap_or(p);
                modes.push(mode(&slug(stem), &pretty(stem), p, ""));
            }
            if modes.is_empty() {
                return Err("No launch script (.cmd/.bat) or .exe in this folder".into());
            }
            found.push(format!("{} launch entr{}", modes.len(), if modes.len() == 1 { "y" } else { "ies" }));
            if has("logs/play.log") {
                log_path = Some(dir.join("logs").join("play.log"));
            }
        }
    }

    if version.is_none() {
        version = git_branch(&dir);
    }
    if let Some(g) = &game_dir {
        if Path::new(g).join("game_scarlett_master.exe").exists() {
            found.push(format!("game folder {g}"));
        } else {
            warnings.push(format!("no game_scarlett_master.exe in {g}: run configure.cmd"));
        }
    } else if family == "larp" || family == "gimzzy" || family == "dilih" || family == "vodka" {
        warnings.push("no game folder in options.ini: run configure.cmd".into());
    }
    if let Some(d) = &data_dir {
        if d.join("7952987A").join("saves").is_dir() {
            found.push("saves found".into());
        }
    }

    // Default to Series S where there is one: the lighter mode runs on more cards.
    // Elsewhere, skip backups and profiling scripts (Play-8GB-stock, Profile-...).
    let default_mode = modes
        .iter()
        .find(|m| m.id == if family == "clancy" { "configured" } else { "series-s" })
        .or_else(|| modes.iter().find(|m| !["stock", "profile", "backup", "old"].iter().any(|w| m.id.contains(w))))
        .unwrap_or(&modes[0])
        .id
        .clone();
    let fork = Fork {
        id: slug(&folder),
        name: folder.replace('-', " "),
        path: dir.to_string_lossy().into_owned(),
        family: family.into(),
        version,
        modes,
        default_mode,
        log_path: log_path.map(|p| p.to_string_lossy().into_owned()),
        data_dir: data_dir.map(|p| p.to_string_lossy().into_owned()),
        game_dir,
        icon: None,
        background: None,
        playtime_secs: 0,
        last_played: None,
        added: chrono::Utc::now().timestamp(),
        favorite: false,
        intro: false,
        // Filled in when the fork joins the library (the source lookup runs git; detection stays fast).
        placeholder: None,
        save_separate: false,
        source: None,
        pinned: false,
    };
    Ok(Detected { fork, found, warnings })
}

/// Every subfolder of `parent` that looks like a known fork family (not generic: source trees have .cmd files too).
pub fn scan(parent: &str) -> Vec<Detected> {
    let mut v: Vec<Detected> = fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| detect(&e.path().to_string_lossy()).ok())
        .filter(|d| d.fork.family != "generic")
        .collect();
    v.sort_by(|a, b| a.fork.name.to_lowercase().cmp(&b.fork.name.to_lowercase()));
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn clancy_is_detected_before_legacy_series_scripts() {
        let dir = std::env::temp_dir().join(format!("fl-clancy-detect-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        for file in ["bin/clancy.exe", "Clancy Launcher.exe", "series-s.cmd", "series-x.cmd"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        std::fs::write(dir.join("VERSION"), "1.7.8\n").unwrap();
        std::fs::write(dir.join("launcher.ini"), "game_dir = C:\\Game with spaces\n").unwrap();
        let f = super::detect(&dir.to_string_lossy()).unwrap().fork;
        assert_eq!(f.family, "clancy");
        assert_eq!(f.default_mode, "configured");
        assert_eq!(f.modes.len(), 3);
        assert_eq!(f.version.as_deref(), Some("1.7.8"));
        assert_eq!(f.game_dir.as_deref(), Some(r"C:\Game with spaces"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// SCAN_DIR=<folder with builds> cargo test scan_builds_folder -- --ignored --nocapture
    #[test]
    #[ignore]
    fn scan_builds_folder() {
        for d in super::scan(&std::env::var("SCAN_DIR").expect("SCAN_DIR")) {
            let f = &d.fork;
            println!("{} [{}] modes={:?} default={} ver={:?}\n  log={:?}\n  data={:?}\n  found={:?}\n  warn={:?}",
                f.name, f.family, f.modes.iter().map(|m| &m.label).collect::<Vec<_>>(), f.default_mode, f.version,
                f.log_path, f.data_dir, d.found, d.warnings);
        }
    }
}
