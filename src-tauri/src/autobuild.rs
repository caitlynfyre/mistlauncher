//! Add a fork from a git link: clone (or reuse) the source next to the other forks, build it at low
//! priority, package it, carry the shader/pipeline cache and the newest save, and add it to the
//! library with its source linked, so the Update button follows it from then on.
//!
//! larp-based repos (apps\larp) become a package like the hand-built ones: the runtime files that
//! are not in the source (dlss, fsr, D3D12, SDL3, launch scripts, options.ini, bindings.ini) come
//! from an existing larp fork, the exe and replacement shaders from this build. Repos that are a
//! fork themselves (Play-*.cmd or series-*.cmd at the top, like Darner) are built in place.

use crate::runner::say;
use crate::store::{self, Fork};
use crate::{art, detect, runtimes, saves, updater, AppState};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use tauri::{AppHandle, Emitter, Runtime};

/// The console the build streams to (not a fork yet).
pub const CONSOLE: &str = "autobuild";
/// Left in a fork the autobuilder made until the fork is safely in the library; a launcher start
/// imports any folder that still has it (the launcher was closed mid-build, or the library was
/// written by another copy of the launcher meanwhile).
pub const PENDING: &str = ".mist-pending";
/// Files in a template's bin\ that are mods or old builds, not larp's runtime.
const NOT_RUNTIME: [&str; 6] = ["winmm.dll", "winmm.pdb", "dinput8.dll", "version.dll", "protagonist-swap.ini", "dxgi.dll"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub url: String,
    /// A folder name to suggest, from the repo's name and newest release.
    pub name: String,
    pub default_branch: String,
    /// Release tags, newest first, plain vX.Y.Z ones before other flavours.
    pub tags: Vec<String>,
    pub larp_templates: Vec<String>,
    /// Release downloads for Windows per tag asked about (the link's, or the newest): names, the one for this PC first.
    pub downloads: Vec<String>,
    pub download_tag: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub url: String,
    /// A tag or a branch.
    pub git_ref: String,
    /// Shown in the library; the folder is the same with spaces as dashes.
    pub name: String,
    /// The folder new builds go in.
    pub root: String,
    /// Fork id to take larp's runtime files (and cache, settings) from; None = the last played larp fork.
    pub template: Option<String>,
    pub carry_cache: bool,
    pub carry_save: bool,
    /// `source`: clone and build. `release`: the project's own release download.
    #[serde(default = "from_source")]
    pub method: String,
    /// The release file to take; None = the one that fits this PC.
    #[serde(default)]
    pub asset: Option<String>,
}

fn from_source() -> String {
    "source".into()
}

/// The folder a build's name becomes.
pub fn folder_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if !safe(n, " ._()-+") || n.starts_with(['.', '-']) || n.ends_with('.') {
        return Err("the name can have letters, digits, spaces and . _ ( ) - + only".into());
    }
    Ok(n.replace(' ', "-"))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AutobuildEvent {
    /// running | done | failed
    pub phase: String,
    pub message: String,
    pub fork_id: Option<String>,
}

fn safe(s: &str, extra: &str) -> bool {
    // No leading dash: git would read it as an option.
    !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn check_url(url: &str) -> Result<(), String> {
    let ok = (url.starts_with("https://") || url.starts_with("git@") || url.starts_with("ssh://"))
        && safe(url, ":/._-@~+");
    if ok { Ok(()) } else { Err("that doesn't look like a git link (https://… or git@…)".into()) }
}

fn norm(url: &str) -> String {
    url.trim().trim_end_matches('/').trim_end_matches(".git").to_lowercase()
}

/// Turns a release page or repo page link into the repo link:
/// https://github.com/o/r/releases/tag/v1.2.3 -> (https://github.com/o/r, Some(v1.2.3)).
pub fn split_link(link: &str) -> (String, Option<String>) {
    let link = link.trim().trim_end_matches('/');
    for marker in ["/releases/tag/", "/tree/", "/-/tags/", "/-/tree/", "/commits/"] {
        if let Some((repo, r)) = link.split_once(marker) {
            return (repo.to_string(), Some(r.to_string()).filter(|r| !r.is_empty()));
        }
    }
    for marker in ["/releases", "/tags"] {
        if let Some(repo) = link.strip_suffix(marker) {
            return (repo.to_string(), None);
        }
    }
    (link.to_string(), None)
}

fn larp_templates(state: &AppState) -> Vec<Fork> {
    let lib = state.lib.lock().unwrap();
    let mut v: Vec<Fork> = lib.forks.iter().filter(|f| f.family == "larp" && Path::new(&f.path).join("bin").join("launch.ps1").is_file()).cloned().collect();
    v.sort_by_key(|f| std::cmp::Reverse(f.last_played.unwrap_or(f.added)));
    v
}

/// What the link points at: its tags and default branch, for the picker.
pub fn inspect(state: &AppState, link: &str) -> Result<(RepoInfo, Option<String>), String> {
    let (url, picked) = split_link(link);
    check_url(&url)?;
    let here = Path::new(".");
    let head = updater::git(here, &["ls-remote", "--symref", &url, "HEAD"]).map_err(|e| format!("can't reach {url}: {}", e.lines().last().unwrap_or("")))?;
    let default_branch = head
        .lines()
        .find_map(|l| l.strip_prefix("ref: refs/heads/").and_then(|r| r.split('\t').next()))
        .unwrap_or("main")
        .to_string();
    let out = updater::git(here, &["ls-remote", "--tags", &url])?;
    let mut tags: Vec<String> = out
        .lines()
        .filter_map(|l| l.split_once('\t')?.1.strip_prefix("refs/tags/"))
        .filter(|t| !t.ends_with("^{}"))
        .map(str::to_string)
        .collect();
    let plain = |t: &str| updater::flavour(t).chars().all(|c| c == '.' || c == 'v' || c == 'V');
    tags.sort_by(|a, b| plain(b).cmp(&plain(a)).then(updater::version_key(b).cmp(&updater::version_key(a))));
    tags.truncate(60);
    let repo_name = url.trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("fork").to_string();
    let first = picked.clone().or_else(|| tags.first().cloned()).unwrap_or_else(|| default_branch.clone());
    let pretty = |s: &str| {
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let name = format!("{} {}", pretty(&repo_name), first.trim_start_matches(['v', 'V']));
    let larp_templates = larp_templates(state).into_iter().map(|f| f.id).collect();
    // Release downloads are a GitHub thing; elsewhere (or offline) building from source still works.
    let rel = crate::net::github_repo(&url).and_then(|r| {
        let tagged = picked.as_deref().and_then(|t| crate::net::release(&r, Some(t)).ok().flatten());
        tagged.or_else(|| if picked.is_none() { crate::net::release(&r, None).ok().flatten() } else { None })
    });
    let vendor = crate::hw::detect().gpus.first().map(|g| g.vendor.clone()).unwrap_or_default();
    let mut downloads: Vec<String> = vec![];
    if let Some(r) = &rel {
        if let Some(a) = crate::net::best_asset(&r.assets, &vendor) {
            downloads.push(a.name.clone());
        }
        for a in &r.assets {
            if a.name.ends_with(".zip") && !a.name.to_lowercase().contains("linux") && !a.name.to_lowercase().contains("update") && !downloads.contains(&a.name) {
                downloads.push(a.name.clone());
            }
        }
    }
    let download_tag = rel.map(|r| r.tag);
    Ok((RepoInfo { url, name, default_branch, tags, larp_templates, downloads, download_tag }, picked))
}

/// Starts the whole job in the background. Progress: the `autobuild` console and `autobuild` events.
pub fn start<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, req: Request) -> Result<(), String> {
    if state.run.lock().unwrap().is_some() {
        return Err("stop the game first: no builds while you play".into());
    }
    {
        let mut u = state.updating.lock().unwrap();
        if let Some(other) = u.as_ref() {
            return Err(format!("{other} is building: wait for it"));
        }
        *u = Some(format!("new: {}", req.name));
    }
    crate::runner::clear_history(state, CONSOLE);
    let app = app.clone();
    let state = state.clone();
    let _ = app.emit("autobuild", AutobuildEvent { phase: "running".into(), message: format!("Building {}", req.name), fork_id: None });
    thread::spawn(move || {
        let res = run(&app, &state, &req, CONSOLE);
        *state.updating.lock().unwrap() = None;
        let ev = match res {
            Ok((id, msg)) => {
                say(&app, &state, CONSOLE, "info", format!("✓ {msg}"));
                AutobuildEvent { phase: "done".into(), message: msg, fork_id: Some(id) }
            }
            Err(e) => {
                say(&app, &state, CONSOLE, "error", format!("✗ {e}"));
                updater::explain(&app, &state, CONSOLE, None, &updater::console_text(&state, CONSOLE), "");
                AutobuildEvent { phase: "failed".into(), message: e, fork_id: None }
            }
        };
        let _ = app.emit("autobuild", ev);
        let _ = app.emit("library-changed", ());
    });
    Ok(())
}

/// The job. Returns the new fork's id and a summary.
pub fn run<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, req: &Request, console: &str) -> Result<(String, String), String> {
    let log = |t: String| say(app, state, console, "info", t);
    check_url(&req.url)?;
    if !safe(&req.git_ref, "._/-+") {
        return Err("pick a tag or branch".into());
    }
    let name = req.name.trim();
    let folder = folder_name(name)?;
    let root = PathBuf::from(req.root.trim());
    if !root.is_absolute() {
        return Err("pick the folder new builds go in".into());
    }
    fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let dest = root.join(&folder);
    if dest.exists() && fs::read_dir(&dest).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(format!("{} already exists: pick another name", dest.display()));
    }
    if req.method == "release" {
        return install_release(app, state, req, &dest, console);
    }
    let src = root.join(format!("{}-src", folder.to_lowercase()));
    let here = Path::new(".");
    let is_tag = !updater::git(here, &["ls-remote", "--tags", &req.url, &format!("refs/tags/{}", req.git_ref)])?.is_empty();

    // 1. Source.
    if src.join(".git").exists() {
        let remote = updater::git(&src, &["remote", "get-url", "origin"]).unwrap_or_default();
        if norm(&remote) != norm(&req.url) {
            return Err(format!("{} already holds another repo ({remote})", src.display()));
        }
        if !updater::git(&src, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
            return Err(format!("{} has uncommitted changes: commit or stash them first", src.display()));
        }
        log(format!("source: reusing {}, fetching {}…", src.display(), req.git_ref));
        if is_tag {
            updater::git(&src, &["fetch", "--no-tags", "origin", "tag", &req.git_ref])?;
            updater::git(&src, &["-c", "advice.detachedHead=false", "checkout", "--detach", &format!("refs/tags/{}", req.git_ref)])?;
        } else {
            updater::git(&src, &["fetch", "origin", &req.git_ref])?;
            if updater::git(&src, &["rev-parse", "--verify", "-q", &format!("refs/heads/{}", req.git_ref)]).is_ok() {
                updater::git(&src, &["checkout", &req.git_ref])?;
                if let Err(e) = updater::git(&src, &["rebase", "FETCH_HEAD"]) {
                    let _ = updater::git(&src, &["rebase", "--abort"]);
                    return Err(format!("your commits on {} clash with the new code: nothing changed ({})", req.git_ref, e.lines().next().unwrap_or("")));
                }
            } else {
                updater::git(&src, &["checkout", "-b", &req.git_ref, "FETCH_HEAD"])?;
            }
        }
    } else {
        if src.exists() {
            return Err(format!("{} exists and is not a git clone", src.display()));
        }
        log(format!("cloning {} at {} into {}…", req.url, req.git_ref, src.display()));
        updater::run_streamed(
            app,
            state,
            console,
            &root,
            &format!("git -c advice.detachedHead=false clone --branch {} \"{}\" \"{}\"", req.git_ref, req.url, src.display()),
        )
        .map_err(|e| format!("cloning failed: {e}"))?;
    }
    let sha = updater::git(&src, &["rev-parse", "--short", "HEAD"])?;

    // 2. What it is, and the build.
    let larp = src.join("apps").join("larp").is_dir();
    let in_place = !larp && detect::detect(&src.to_string_lossy()).map(|d| d.fork.family != "generic" || !d.fork.modes.is_empty()).unwrap_or(false);
    if !larp && !in_place {
        return Err("this repo is neither larp-based (apps\\larp) nor a build with its own launchers (Play-*.cmd / series-*.cmd): nothing to package".into());
    }
    // VODKA keeps larp's crate name but builds vodka.exe and has its own package layout.
    let vodka = larp && fs::read_to_string(src.join("apps").join("larp").join("Cargo.toml")).is_ok_and(|t| t.contains("name = \"vodka\""));
    let build = if vodka { updater::VODKA_BUILD.to_string() } else if larp { "cargo build --release -p larp".to_string() } else { "cargo build --release".to_string() };
    if src.join("Cargo.toml").is_file() {
        log(format!("building {} @ {sha} at low priority: {build}", req.git_ref));
        updater::run_streamed(app, state, console, &src, &build)?;
    }

    let fork_dir = if vodka {
        package_vodka(app, state, req, &src, &dest, &sha, console)?
    } else if larp {
        package_larp(app, state, req, &src, &dest, &sha, is_tag, &build, console)?
    } else {
        src.clone()
    };
    let id = add(app, state, &fork_dir, name, None, console)?;

    // 4. The newest save from any other fork.
    let mut summary = format!("{name} built from {} @ {sha} and added to the library", req.git_ref);
    if req.carry_save {
        match carry_save(state, &id) {
            Ok(Some(msg)) => {
                log(msg.clone());
                if larp {
                    append_build_txt(&fork_dir, &msg);
                }
                summary.push_str(&format!("; {msg}"));
            }
            Ok(None) => log("save: no other build has one yet".into()),
            Err(e) => say(app, state, console, "warn", format!("save: not copied ({e})")),
        }
    }
    Ok((id, summary))
}

/// Into the library, linked to its source, with its runtime files and a game folder.
fn add<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, dir: &Path, name: &str, source: Option<store::Source>, console: &str) -> Result<String, String> {
    let _ = fs::write(dir.join(PENDING), name);
    let mut found = detect::detect(&dir.to_string_lossy())?.fork;
    found.name = name.to_string();
    found.source = source.or_else(|| updater::detect_source(dir, &found.family));
    if let Err(e) = runtimes::adopt_game_dir(state, &mut found) {
        say(app, state, console, "warn", format!("game folder: {e}"));
    }
    runtimes::ensure_quietly(app, state, console, &found);
    if let Err(e) = crate::runner::deploy(&found.family, dir) {
        say(app, state, console, "warn", format!("start files: {e}"));
    }
    let id = {
        let mut lib = state.lib.lock().unwrap();
        let id = crate::insert_fork(&mut lib, found);
        lib.selected = Some(id.clone());
        art::assign_missing(&mut lib, &state.data_dir);
        store::save(&state.data_dir, &lib)?;
        id
    };
    let _ = fs::remove_file(dir.join(PENDING));
    Ok(id)
}

/// The project's own release download as a build: nothing is compiled.
fn install_release<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, req: &Request, dest: &Path, console: &str) -> Result<(String, String), String> {
    let log = |t: String| say(app, state, console, "info", t);
    let repo = crate::net::github_repo(&req.url).ok_or("release downloads work for GitHub projects: build from source instead")?;
    let work = dest.with_file_name(".mist-download");
    let res = runtimes::fetch_package(&repo, Some(&req.git_ref), req.asset.as_deref(), &work, &log).and_then(|(r, a, pkg)| {
        if dest.is_dir() {
            fs::remove_dir(dest).map_err(|e| format!("{}: {e}", dest.display()))?; // only ever an empty one
        }
        fs::rename(&pkg, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        if !dest.join("BUILD.txt").is_file() && !dest.join("VERSION").is_file() {
            let _ = fs::write(dest.join("BUILD.txt"), format!("{}\r\n", crate::updater::release_line(&repo, &r.tag, &a.name)));
        }
        Ok((r.tag, a.name))
    });
    let _ = fs::remove_dir_all(&work);
    let (tag, asset) = res?;
    let name = req.name.trim();
    let id = add(app, state, dest, name, Some(runtimes::release_source(&req.url, &tag, &asset)), console)?;
    let mut summary = format!("{name} installed from {repo} {tag} and added to the library");
    if req.carry_save {
        match carry_save(state, &id) {
            Ok(Some(m)) => summary.push_str(&format!("; {m}")),
            Ok(None) => {}
            Err(e) => say(app, state, console, "warn", format!("save: not copied ({e})")),
        }
    }
    Ok((id, summary))
}

/// VODKA from source, laid out like its release: the exe at the top, its shaders and scripts beside it.
fn package_vodka<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, req: &Request, src: &Path, dest: &Path, sha: &str, console: &str) -> Result<PathBuf, String> {
    let log = |t: String| say(app, state, console, "info", t);
    log(format!("packaging into {}…", dest.display()));
    fs::create_dir_all(dest.join("scripts")).map_err(|e| e.to_string())?;
    let exe = src.join("target").join("x86_64-pc-windows-msvc").join("release").join("vodka.exe");
    fs::copy(&exe, dest.join("vodka.exe")).map_err(|e| format!("vodka.exe: {e}"))?;
    for n in ["LICENSE", "README.md", "CHANGELOG.md", "scripts/get-runtimes.ps1"] {
        let _ = fs::copy(src.join(n), dest.join(n));
    }
    if src.join("licenses").is_dir() {
        saves::copy_tree_count(&src.join("licenses"), &dest.join("licenses")).map_err(|e| format!("licenses: {e}"))?;
    }
    log(updater::install_shader_replace(src, &dest.join("vodka.exe"), "")?.ok_or("the build made no replacement shaders: a Windows SDK (dxc.exe) is needed")?);
    let line = format!("VODKA {}, built from source {} by Mist Launcher, commit {sha}, source {}\r\n", req.git_ref, chrono::Local::now().format("%Y-%m-%d %H:%M"), src.display());
    fs::write(dest.join("BUILD.txt"), line).map_err(|e| e.to_string())?;
    Ok(dest.to_path_buf())
}

#[allow(clippy::too_many_arguments)]
fn package_larp<R: Runtime>(
    app: &AppHandle<R>,
    state: &Arc<AppState>,
    req: &Request,
    src: &Path,
    dest: &Path,
    sha: &str,
    is_tag: bool,
    build: &str,
    console: &str,
) -> Result<PathBuf, String> {
    let log = |t: String| say(app, state, console, "info", t);
    let templates = larp_templates(state);
    let tpl = match req.template.as_deref() {
        Some("release") => None,
        Some(id) => Some(templates.iter().find(|f| f.id == id).ok_or("that build is no longer in the library")?),
        None => templates.first(),
    };
    // No larp build to borrow from: the project's own full release has every runtime file.
    let work = dest.with_file_name(".mist-download");
    let (tpl_dir, tpl_name) = match tpl {
        Some(f) => (PathBuf::from(&f.path), f.name.clone()),
        None => {
            let repo = crate::net::github_repo(&req.url).ok_or("add a larp build first: its runtime files (dlss, fsr, D3D12, SDL3) are needed, and this project has no GitHub release to take them from")?;
            let (r, _, pkg) = runtimes::fetch_package(&repo, is_tag.then_some(req.git_ref.as_str()), None, &work, &log)?;
            (pkg, format!("the {} release", r.tag))
        }
    };
    log(format!("packaging into {} with the runtime files of {tpl_name}…", dest.display()));
    fs::create_dir_all(dest.join("bin")).map_err(|e| e.to_string())?;

    // Top-level scripts and ini files (game folder included); not its data, logs, saves or BUILD.txt.
    for e in fs::read_dir(&tpl_dir).map_err(|e| e.to_string())?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let low = n.to_lowercase();
        if e.path().is_file() && low != "build.txt" && !low.ends_with(".lnk") {
            fs::copy(e.path(), dest.join(&n)).map_err(|e| format!("{n}: {e}"))?;
        }
    }
    fs::create_dir_all(dest.join("mods")).ok();

    // bin\: the runtime, without the old exe, its replacement shaders or mods.
    let mut skipped = vec![];
    for e in fs::read_dir(tpl_dir.join("bin")).map_err(|e| e.to_string())?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let low = n.to_lowercase();
        let old_build = low.starts_with("larp") && (low.ends_with(".exe") || low.ends_with(".pdb"));
        if old_build || low.starts_with("shader-replace") || NOT_RUNTIME.contains(&low.as_str()) {
            if !old_build && !low.starts_with("shader-replace") {
                skipped.push(n);
            }
            continue;
        }
        let to = dest.join("bin").join(&n);
        if e.path().is_dir() {
            saves::copy_tree_count(&e.path(), &to).map_err(|e| format!("bin\\{n}: {e}"))?;
        } else {
            fs::copy(e.path(), &to).map_err(|e| format!("bin\\{n}: {e}"))?;
        }
    }
    if !skipped.is_empty() {
        log(format!("left out as mods: {}", skipped.join(", ")));
    }

    // This build's exe and replacement shaders.
    let exe = src.join("target").join("release").join("larp.exe");
    fs::copy(&exe, dest.join("bin").join("larp.exe")).map_err(|e| format!("larp.exe: {e}"))?;
    let _ = fs::copy(exe.with_extension("pdb"), dest.join("bin").join("larp.pdb"));
    let shaders = updater::install_shader_replace(src, &dest.join("bin").join("larp.exe"), "")?.unwrap_or_else(|| "no replacement shaders in this build".into());
    log(shaders.clone());

    // The shader translations and pipeline catalog: a first start that rebuilds hours of pipelines
    // otherwise. larp keys each entry, so whatever this build can't use is just skipped.
    let cache_line = if req.carry_cache && tpl_dir.join("cache").is_dir() {
        log(format!("copying the shader/pipeline cache of {tpl_name}…"));
        let (files, bytes) = copy_logged(app, state, console, &tpl_dir.join("cache"), &dest.join("cache"))?;
        let gb = bytes as f64 / 1e9;
        log(format!("cache: {files} files, {gb:.1} GB"));
        format!("shader/pipeline cache: copied from {tpl_name} ({files} files, {gb:.1} GB)")
    } else {
        "shader/pipeline cache: none carried (the first start builds it)".into()
    };

    // The game settings that go with the runtime (settings.ini sits beside the saves).
    let mut settings_line = String::new();
    if let (Some(from), Some(dd)) = (tpl.and_then(|t| t.data_dir.as_deref()).and_then(saves::title_dir), Some(dest.join("data").join("7952987A"))) {
        fs::create_dir_all(&dd).ok();
        if from.join("settings.ini").is_file() && fs::copy(from.join("settings.ini"), dd.join("settings.ini")).is_ok() {
            settings_line = format!("settings.ini from {tpl_name}");
        }
    } else {
        fs::create_dir_all(dest.join("data").join("7952987A")).ok();
    }

    let (kind, what) = if is_tag { ("tag", req.git_ref.clone()) } else { ("branch", req.git_ref.clone()) };
    let lines = [
        format!("larp {what}, built from source {} by Mist Launcher ({build})", chrono::Local::now().format("%Y-%m-%d %H:%M")),
        format!("source: {}, {kind} {what} = commit {sha} ({})", src.display(), req.url),
        format!("runtime files (dlss, fsr, D3D12, SDL3, launch scripts, options.ini, bindings.ini) from {tpl_name}"),
        shaders,
        cache_line,
        settings_line,
    ];
    let text: String = lines.iter().filter(|l| !l.is_empty()).map(|l| format!("{l}\r\n")).collect();
    fs::write(dest.join("BUILD.txt"), text).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&work);
    Ok(dest.to_path_buf())
}

fn append_build_txt(dir: &Path, line: &str) {
    let p = dir.join("BUILD.txt");
    let mut t = fs::read_to_string(&p).unwrap_or_default();
    t.push_str(&format!("{line}\r\n"));
    let _ = fs::write(p, t);
}

/// Copies a tree, telling the console how far it got every few thousand files.
fn copy_logged<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, console: &str, src: &Path, dst: &Path) -> Result<(u64, u64), String> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((s, d)) = stack.pop() {
        fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        for e in fs::read_dir(&s).map_err(|e| format!("{}: {e}", s.display()))?.flatten() {
            let to = d.join(e.file_name());
            if e.path().is_dir() {
                stack.push((e.path(), to));
            } else {
                bytes += fs::copy(e.path(), &to).map_err(|er| format!("{}: {er}", e.path().display()))?;
                files += 1;
                if files % 5000 == 0 {
                    say(app, state, console, "info", format!("  {files} files, {:.1} GB…", bytes as f64 / 1e9));
                }
            }
        }
    }
    Ok((files, bytes))
}

/// Forks the autobuilder finished that never reached the library: (folder, name).
pub fn pending(root: &Path) -> Vec<(PathBuf, String)> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = fs::read_to_string(e.path().join(PENDING)).ok()?;
            Some((e.path(), name.trim().to_string()))
        })
        .collect()
}

/// The newest save of any other (not separate) fork into the new one.
fn carry_save(state: &AppState, id: &str) -> Result<Option<String>, String> {
    let lib = state.lib.lock().unwrap().clone();
    let locs = saves::locations(&lib);
    let best = locs
        .iter()
        .filter(|l| !l.fork_ids.iter().any(|i| i == id) && !l.separate && l.newest.is_some())
        .max_by_key(|l| l.newest)
        .ok_or("none")
        .ok();
    let Some(best) = best else { return Ok(None) };
    saves::transfer(&state.data_dir, &lib, &best.fork_ids[0], id)?;
    let names: Vec<String> = best.fork_ids.iter().filter_map(|i| lib.forks.iter().find(|f| &f.id == i).map(|f| f.name.clone())).collect();
    let when = best.newest.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
    Ok(Some(format!("save: copied from {} ({}), newest file {when}", names.join(" / "), best.dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_tags() {
        assert_eq!(split_link("https://github.com/larpcity/larp/releases/tag/v1.2.3"), ("https://github.com/larpcity/larp".into(), Some("v1.2.3".into())));
        assert_eq!(split_link("https://github.com/larpcity/larp/tree/main/"), ("https://github.com/larpcity/larp".into(), Some("main".into())));
        assert_eq!(split_link("https://github.com/larpcity/larp.git"), ("https://github.com/larpcity/larp.git".into(), None));
        assert!(check_url("https://github.com/a/b\" & calc").is_err());
        let ls = "a\trefs/tags/v1.2.3\nb\trefs/tags/v1.2.3-linux.1\nc\trefs/tags/v1.2.3-amd\nd\trefs/tags/v2026.12.05-enhanced-v5\ne\trefs/tags/v1.1.12\n";
        assert_eq!(updater::newest_tag(ls, None).unwrap().0, "v1.2.3");
        assert_eq!(updater::newest_tag(ls, Some(&updater::flavour("v1.1.12-amd"))).unwrap().0, "v1.2.3-amd");
        assert_eq!(updater::newest_tag(ls, Some(&updater::flavour("v2026.12.05-enhanced-v4"))).unwrap().0, "v2026.12.05-enhanced-v5");
    }
}

#[cfg(test)]
mod real {
    use super::*;

    /// Runs the whole job for real against a library copy:
    /// AB_DATA=<data dir with library.json> AB_URL=.. AB_REF=.. AB_NAME=.. AB_ROOT=.. [AB_TEMPLATE=id]
    /// cargo test --release real_autobuild -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_autobuild() {
        let v = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let data = PathBuf::from(v("AB_DATA"));
        let state = Arc::new(AppState::new(data.clone(), store::load(&data)));
        let app = tauri::test::mock_app();
        let req = Request {
            url: v("AB_URL"),
            git_ref: v("AB_REF"),
            name: v("AB_NAME"),
            root: v("AB_ROOT"),
            template: std::env::var("AB_TEMPLATE").ok(),
            carry_cache: true,
            carry_save: true,
            method: std::env::var("AB_METHOD").unwrap_or_else(|_| "source".into()),
            asset: None,
        };
        let res = run(app.handle(), &state, &req, CONSOLE);
        for l in crate::runner::history(&state, CONSOLE) {
            if !l.text.starts_with("   Compiling") {
                println!("[{}] {}", l.lvl, l.text);
            }
        }
        let (id, msg) = res.unwrap();
        println!("=> {id}: {msg}");
    }

    /// Adds a build folder the way an install ends: AB_DATA=<copy of a data dir> AB_DIR=<copy of a build>
    /// cargo test real_add -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_add() {
        let (data, dir) = (PathBuf::from(std::env::var("AB_DATA").expect("AB_DATA")), PathBuf::from(std::env::var("AB_DIR").expect("AB_DIR")));
        let state = Arc::new(AppState::new(data.clone(), store::load(&data)));
        let app = tauri::test::mock_app();
        let id = add(app.handle(), &state, &dir, "Added", None, CONSOLE).unwrap();
        for l in crate::runner::history(&state, CONSOLE) {
            println!("[{}] {}", l.lvl, l.text);
        }
        let f = state.lib.lock().unwrap().forks.iter().find(|f| f.id == id).cloned().unwrap();
        for m in &f.modes {
            assert!(dir.join(&m.script).is_file(), "{} is missing after adding", m.script);
        }
    }
}
