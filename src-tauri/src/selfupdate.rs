//! Updates Mist Launcher itself, only when the player presses the button: the newest release of the
//! repo named in Cargo.toml, checked against the SHA-256 GitHub lists for it, swapped in by renaming.
//! The exe it replaces stays beside it as `MistLauncher.exe.old`.

use crate::{net, updater};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

/// The repo a fork of Mist Launcher should change (Cargo.toml, `repository`).
pub const REPO: &str = env!("CARGO_PKG_REPOSITORY");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const EXE: &str = "MistLauncher.exe";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SelfStatus {
    pub current: String,
    /// The newer version, when there is one.
    pub available: Option<String>,
    pub notes: String,
    pub page: String,
    /// Said when there is nothing to update to.
    pub message: String,
}

fn newer(tag: &str, current: &str) -> bool {
    updater::version_key(tag) > updater::version_key(current)
}

fn latest() -> Result<Option<net::Release>, String> {
    let repo = net::github_repo(REPO).ok_or("the launcher's repository link is not a GitHub one")?;
    net::release(&repo, None)
}

fn pick(r: &net::Release) -> Option<&net::Asset> {
    r.assets.iter().find(|a| a.name.starts_with("MistLauncher") && a.name.ends_with(".zip"))
}

pub fn check() -> Result<SelfStatus, String> {
    let page = format!("{REPO}/releases");
    let none = |m: &str| SelfStatus { current: VERSION.into(), available: None, notes: String::new(), page: page.clone(), message: m.into() };
    let Some(r) = latest()? else { return Ok(none("No release has been published yet")) };
    if !newer(&r.tag, VERSION) {
        return Ok(none("You have the newest version"));
    }
    Ok(SelfStatus { current: VERSION.into(), available: Some(r.tag.clone()), notes: r.notes.chars().take(4000).collect(), page: r.page, message: String::new() })
}

/// Swaps `new` in for `exe`, keeping the old one as `.old`. On any failure the old one is back.
fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let old = PathBuf::from(format!("{}.old", exe.display()));
    if old.exists() {
        fs::remove_file(&old).map_err(|e| format!("{}: {e}", old.display()))?;
    }
    fs::rename(exe, &old).map_err(|e| format!("can't replace the launcher in this folder: {e}"))?;
    if let Err(e) = fs::copy(new, exe) {
        let _ = fs::remove_file(exe);
        let _ = fs::rename(&old, exe);
        return Err(format!("installing the new version: {e}"));
    }
    Ok(())
}

/// Downloads, checks and installs the newest release, then starts it. The caller quits afterwards.
pub fn install(data: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case(EXE)) {
        return Err(format!("this copy is not {EXE} (a development build): update it with git"));
    }
    let r = latest()?.ok_or("no release has been published yet")?;
    if !newer(&r.tag, VERSION) {
        return Err("you already have the newest version".into());
    }
    let a = pick(&r).ok_or_else(|| format!("release {} has no MistLauncher zip", r.tag))?;
    let work = data.join("selfupdate");
    let zip = work.join("update.zip");
    net::download(a, &zip, &|_| ())?;
    net::unzip(&zip, &work.join("new"))?;
    let new = net::content_root(&work.join("new")).join(EXE);
    if !new.is_file() {
        return Err(format!("{} holds no {EXE}", a.name));
    }
    swap(&exe, &new)?;
    let _ = fs::remove_dir_all(&work);
    std::process::Command::new(&exe)
        .args(["--after-update", &std::process::id().to_string()])
        .spawn()
        .map_err(|e| format!("the new version is installed but didn't start: {e}"))?;
    Ok(r.tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.9") && newer("v0.1.10", "0.1.9"));
        assert!(!newer("v0.1.0", "0.1.0") && !newer("v0.0.9", "0.1.0"));
        assert!(net::github_repo(REPO).is_some());
    }

    #[test]
    fn swap_keeps_the_old_exe() {
        let d = std::env::temp_dir().join(format!("mist-swap-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let (exe, new) = (d.join("a.exe"), d.join("n.exe"));
        fs::write(&exe, "old").unwrap();
        assert!(swap(&exe, &new).is_err(), "nothing to install");
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old", "a failed swap leaves the old one working");
        fs::write(&new, "new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!((fs::read_to_string(&exe).unwrap(), fs::read_to_string(d.join("a.exe.old")).unwrap()), ("new".into(), "old".into()));
        let _ = fs::remove_dir_all(d);
    }
}
