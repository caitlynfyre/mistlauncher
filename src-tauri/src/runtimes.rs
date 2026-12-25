//! The files a build needs beside its exe that its source doesn't hold (D3D12, DLSS, Streamline,
//! frame generation, FSR, SDL3, replacement shaders): what is missing, and fetching it.
//!
//! Always from the build's own project: the download script it ships (VODKA, Darner), or else the
//! full package of its GitHub release (larp and builds like it). Files already there are kept.

use crate::runner::say;
use crate::store::{Fork, Source};
use crate::updater::{git, run_streamed, UpdateEvent};
use crate::{hw, net, AppState};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use tauri::{AppHandle, Emitter, Runtime};

/// What the family can't start well without, relative to the build.
pub fn missing(f: &Fork) -> Vec<String> {
    let want: &[&str] = match f.family.as_str() {
        "larp" | "gimzzy" | "dilih" => &["bin/D3D12/D3D12Core.dll", "bin/shader-replace", "bin/dlss", "bin/fsr"],
        "vodka" => &["D3D12/D3D12Core.dll", "SDL3.dll", "shader-replace", "dlss", "streamline", "mfg", "fsr"],
        "clancy" => &["bin/D3D12/D3D12Core.dll", "bin/shader-replace"],
        "darner" if hw::detect().windows.starts_with("Windows 10") => &["target/release/D3D12/D3D12Core.dll"],
        _ => &[],
    };
    want.iter().filter(|w| !Path::new(&f.path).join(w).exists()).map(|w| w.to_string()).collect()
}

/// The project of a build: where its releases are, its source's remote, or the one the family is known by.
fn project(f: &Fork) -> Option<String> {
    let s = f.source.as_ref();
    let url = match s {
        Some(s) if s.track == "release" => return net::release_repo(&s.repo),
        Some(s) => git(Path::new(&s.repo), &["remote", "get-url", &s.remote]).ok(),
        None => None,
    };
    url.as_deref().and_then(net::github_repo).or_else(|| (f.family == "larp").then(|| "larpcity/larp".to_string()))
}

/// The unpacked full release package of a project, for this PC's card. `work` is emptied first.
pub fn fetch_package(repo: &str, tag: Option<&str>, asset: Option<&str>, work: &Path, log: &dyn Fn(String)) -> Result<(net::Release, net::Asset, PathBuf), String> {
    // A branch, or a tag without a release: the latest release's files.
    let mut r = match tag.map(|t| net::release(repo, Some(t))).transpose()?.flatten() {
        Some(r) => r,
        None if asset.is_some() => return Err(format!("{repo} has no release for that tag")),
        None => net::release(repo, None)?.ok_or_else(|| format!("{repo} has no releases"))?,
    };
    net::add_checksums(&mut r)?;
    let vendor = hw::detect().gpus.first().map(|g| g.vendor.clone()).unwrap_or_default();
    let a = match asset {
        Some(n) => r.assets.iter().find(|a| a.name == n),
        None => net::best_asset(&r.assets, &vendor),
    }
    .cloned()
    .ok_or_else(|| format!("{repo} {} has no Windows zip to take the files from", r.tag))?;
    log(format!("downloading {} ({:.0} MB) from {repo} {}…", a.name, a.size as f64 / 1e6, r.tag));
    let zip = work.join("package.zip");
    net::download(&a, &zip, log)?;
    log("checksum matches; unpacking…".into());
    net::unzip(&zip, &work.join("x"))?;
    Ok((r, a, net::content_root(&work.join("x"))))
}

/// Copies what isn't there yet. Returns how many files were added.
pub fn fill_in(from: &Path, to: &Path) -> Result<u32, String> {
    let mut n = 0;
    for e in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let dst = to.join(e.file_name());
        if e.path().is_dir() {
            n += fill_in(&e.path(), &dst)?;
        } else if !dst.exists() {
            fs::create_dir_all(to).map_err(|e| e.to_string())?;
            fs::copy(e.path(), &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            n += 1;
        }
    }
    Ok(n)
}

fn script<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, console: &str, dir: &Path, file: &Path, args: &str) -> Result<(), String> {
    say(app, state, console, "info", format!("running the build's own {}…", file.file_name().unwrap_or_default().to_string_lossy()));
    // Only Windows' own folders on PATH: VODKA's script stops when a second curl.exe (Git's) is there.
    run_streamed(app, state, console, dir, &format!("set \"PATH=%SystemRoot%\\System32;%SystemRoot%;%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\"&& powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\" {args}", file.display())).map_err(|e| e.replace("the build failed", "the download script failed"))
}

/// Gets what a build is missing. Returns a line about what was done.
pub fn ensure<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, console: &str, f: &Fork) -> Result<String, String> {
    let dir = PathBuf::from(&f.path);
    let own = dir.join("scripts").join("get-runtimes.ps1");
    if own.is_file() {
        script(app, state, console, &dir, &own, &format!("-Destination \"{}\"", dir.display()))?;
    } else if f.family == "darner" {
        let s = dir.join("scripts");
        let vendor = hw::detect().gpus.first().map(|g| g.vendor.clone()).unwrap_or_default();
        for n in ["get-d3d12.ps1", if vendor == "nvidia" { "get-nvidia-sdks.ps1" } else { "get-amd-fsr.ps1" }] {
            if s.join(n).is_file() {
                script(app, state, console, &dir, &s.join(n), "")?;
            }
        }
    } else {
        let repo = project(f).ok_or("this build has no linked GitHub project to take the files from: link its source first")?;
        let tag = f.source.as_ref().filter(|s| s.track == "release").map(|s| s.branch.clone());
        let work = state.data_dir.join("downloads").join(&f.id);
        let res = fetch_package(&repo, tag.as_deref(), None, &work, &|t| say(app, state, console, "info", t)).and_then(|(r, _, pkg)| {
            let n = fill_in(&pkg.join("bin"), &dir.join("bin"))?;
            say(app, state, console, "info", format!("{n} missing files added from {} {}", repo, r.tag));
            Ok(())
        });
        let _ = fs::remove_dir_all(&work);
        res?;
    }
    let left = missing(f);
    if left.is_empty() { Ok("runtime files are complete".into()) } else { Err(format!("still missing: {}", left.join(", "))) }
}

/// After an install: fetches only when something is missing; a failure is said, not fatal.
pub fn ensure_quietly<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, console: &str, f: &Fork) {
    if missing(f).is_empty() {
        return;
    }
    if let Err(e) = ensure(app, state, console, f) {
        say(app, state, console, "warn", format!("runtime files: {e}. Try again from the Tune tab."));
    }
}

/// `ensure` in the background, with the build's console showing it.
pub fn start<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, f: Fork) -> Result<(), String> {
    {
        let mut u = state.updating.lock().unwrap();
        if let Some(o) = u.as_ref() {
            return Err(format!("{o} is being worked on: wait for it"));
        }
        *u = Some(f.id.clone());
    }
    let (app, state) = (app.clone(), state.clone());
    let _ = app.emit("update", UpdateEvent { fork_id: f.id.clone(), phase: "running".into(), message: "Getting runtime files…".into() });
    thread::spawn(move || {
        let res = ensure(&app, &state, &f.id, &f);
        *state.updating.lock().unwrap() = None;
        let (phase, message) = match res {
            Ok(m) => ("done", m),
            Err(e) => ("failed", e),
        };
        say(&app, &state, &f.id, if phase == "done" { "info" } else { "error" }, format!("{} {message}", if phase == "done" { "✓" } else { "✗" }));
        let _ = app.emit("update", UpdateEvent { fork_id: f.id.clone(), phase: phase.into(), message });
    });
    Ok(())
}

/// Where a build's game folder comes from when it names none: another build that has one.
pub fn adopt_game_dir(state: &AppState, f: &mut Fork) -> Result<(), String> {
    let good = |d: &Option<String>| d.as_deref().filter(|d| Path::new(d).join("game_scarlett_master.exe").is_file()).map(str::to_string);
    if good(&f.game_dir).is_some() {
        return Ok(());
    }
    let Some(g) = state.lib.lock().unwrap().forks.iter().find_map(|o| good(&o.game_dir)) else { return Ok(()) };
    f.game_dir = Some(g.clone());
    crate::ini::set_game_dir(&state.data_dir, f, &g).map(|_| ())
}

/// The source record of a build installed from a release download.
pub fn release_source(url: &str, tag: &str, asset: &str) -> Source {
    Source {
        repo: url.trim_end_matches('/').trim_end_matches(".git").into(),
        remote: String::new(),
        track: "release".into(),
        branch: tag.into(),
        build: String::new(),
        artifact: asset.into(),
        dest: String::new(),
        last_check: Some(chrono::Utc::now().timestamp()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_only_what_is_missing() {
        let d = std::env::temp_dir().join(format!("mist-fill-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for (p, t) in [("a/larp.exe", "release"), ("a/dlss/x.dll", "x"), ("b/larp.exe", "mine")] {
            fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            fs::write(d.join(p), t).unwrap();
        }
        assert_eq!(fill_in(&d.join("a"), &d.join("b")).unwrap(), 1);
        assert_eq!(fs::read_to_string(d.join("b/larp.exe")).unwrap(), "mine");
        assert!(d.join("b/dlss/x.dll").is_file());
        let _ = fs::remove_dir_all(d);
    }

    /// Downloads a project's release for this PC and checks it unpacks into a build the launcher knows:
    /// RT_DIR=<empty folder> RT_REPO=owner/repo cargo test real_package -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_package() {
        let v = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let (r, a, pkg) = fetch_package(&v("RT_REPO"), None, None, &PathBuf::from(v("RT_DIR")).join("work"), &|t| println!("{t}")).unwrap();
        let d = crate::detect::detect(&pkg.to_string_lossy()).unwrap();
        println!("{} {} -> {} {:?}\nmissing: {:?}", r.tag, a.name, d.fork.family, d.found, missing(&d.fork));
        assert_ne!(d.fork.family, "generic");
    }

    /// Runs a build's own runtime downloads: RT_BUILD=<build folder> cargo test real_runtimes -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_runtimes() {
        let f = crate::detect::detect(&std::env::var("RT_BUILD").expect("RT_BUILD")).unwrap().fork;
        let data = std::env::temp_dir().join(format!("mist-rt-{}", std::process::id()));
        let state = Arc::new(AppState::new(data, Default::default()));
        let app = tauri::test::mock_app();
        println!("missing before: {:?}", missing(&f));
        let res = ensure(app.handle(), &state, "t", &f);
        for l in crate::runner::history(&state, "t") {
            println!("[{}] {}", l.lvl, l.text);
        }
        println!("{}", res.unwrap());
    }
}
