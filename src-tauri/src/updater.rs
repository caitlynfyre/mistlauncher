//! Git update mode: follow a fork's source repo, and when the remote has something new, show an
//! Update button. Update = fetch, put the user's own commits back on top (branch mode) or move to
//! the newest release tag (tag mode), build at low priority, back the old exe up, swap the new one in.
//! Never while a game runs; a clash or a failed build puts the source back and keeps the old exe.

use crate::runner::{say, Line};
use crate::store::{self, Fork, Source};
use crate::{autobuild, net, runtimes, AppState};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use tauri::{AppHandle, Emitter, Runtime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEvent {
    pub fork_id: String,
    /// running | done | failed
    pub phase: String,
    pub message: String,
}

pub(crate) fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        // A scanned folder's own config must not get to name a program to run.
        .args(["-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { format!("git {} failed", args.join(" ")) } else { err })
    }
}

/// Paths written in BUILD.txt, like `source D:\src\larp` or `(D:\src\x\y)`.
fn paths_in(text: &str) -> Vec<PathBuf> {
    text.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',' || c == ';')
        .map(|t| t.trim_end_matches(['.', ':']))
        .filter(|t| t.len() > 3 && t.as_bytes().get(1) == Some(&b':') && t.as_bytes().get(2) == Some(&b'\\'))
        .map(PathBuf::from)
        .collect()
}

/// Works out the source of a fork. Only repos with a remote count: a zip-sourced tree has nothing to pull.
pub fn detect_source(dir: &Path, family: &str) -> Option<Source> {
    let (repo, artifact, dest) = match family {
        "darner" => (dir.to_path_buf(), r"target\release\darner.exe".to_string(), r"target\release\darner.exe".to_string()),
        "larp" | "gimzzy" => {
            let text = fs::read_to_string(dir.join("BUILD.txt")).unwrap_or_default();
            let repo = paths_in(&text).into_iter().find(|p| p.join(".git").exists())?;
            (repo, r"target\release\larp.exe".to_string(), r"bin\larp.exe".to_string())
        }
        // VODKA builds vodka.exe (package larp) for x86-64-v3 with fat LTO, as its release script does.
        "vodka" => {
            let text = fs::read_to_string(dir.join("BUILD.txt")).unwrap_or_default();
            let repo = paths_in(&text).into_iter().find(|p| p.join(".git").exists())?;
            let src = Source {
                build: VODKA_BUILD.into(),
                artifact: r"target\x86_64-pc-windows-msvc\release\vodka.exe".into(),
                dest: "vodka.exe".into(),
                ..Default::default()
            };
            return finish_source(repo, src);
        }
        _ => return None,
    };
    let name = Path::new(&artifact).file_stem()?.to_string_lossy().into_owned();
    let build = if repo.join("apps").join(&name).is_dir() || repo.join("crates").join(&name).is_dir() {
        format!("cargo build --release -p {name}")
    } else {
        "cargo build --release".into()
    };
    finish_source(repo, Source { build, artifact, dest, ..Default::default() })
}

/// VODKA's release build of vodka.exe (scripts/build-release.ps1's flags; build.rs finds dxc itself).
pub(crate) const VODKA_BUILD: &str = "set \"RUSTFLAGS=-C target-cpu=x86-64-v3\" && set CARGO_PROFILE_RELEASE_LTO=fat&& set CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1&& cargo build --release --locked -p larp --target x86_64-pc-windows-msvc";

/// Fills in the repo, remote and track (branch or tag) of a source. Only repos with a remote count.
fn finish_source(repo: PathBuf, src: Source) -> Option<Source> {
    if !repo.join(".git").exists() {
        return None;
    }
    let remote = git(&repo, &["remote"]).ok()?.lines().next()?.trim().to_string();
    let detached = git(&repo, &["symbolic-ref", "-q", "HEAD"]).is_err();
    let on_tag = detached && git(&repo, &["describe", "--exact-match", "--tags", "HEAD"]).is_ok();
    Some(Source {
        repo: repo.to_string_lossy().into_owned(),
        remote,
        track: if on_tag { "tag" } else { "branch" }.into(),
        branch: String::new(),
        ..src
    })
}

/// A tag's flavour: everything but its digits. v1.2.3 and v1.1.12 share "v..", while v1.2.3-amd,
/// v1.2.3-linux.1 and v2026.12.05-enhanced-v5 are other builds a fork must not jump to.
pub(crate) fn flavour(tag: &str) -> String {
    tag.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// The newest tag in `ls-remote --tags` output with the given flavour (None: plain vX.Y.Z).
pub(crate) fn newest_tag(ls_remote: &str, want: Option<&str>) -> Option<(String, String)> {
    let mut best: Option<(Vec<u64>, String, String)> = None;
    for l in ls_remote.lines() {
        let Some((sha, r)) = l.split_once('\t') else { continue };
        let Some(tag) = r.strip_prefix("refs/tags/") else { continue };
        let (tag, peeled) = match tag.strip_suffix("^{}") { Some(t) => (t, true), None => (tag, false) };
        let fl = flavour(tag);
        let ok = match want {
            Some(w) => fl == w,
            None => !fl.is_empty() && fl.chars().all(|c| c == '.' || c == 'v' || c == 'V'),
        };
        let k = version_key(tag);
        if !ok || k.is_empty() {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((bk, bt, _)) => k > *bk || (bt == tag && peeled),
        };
        if replace {
            best = Some((k, tag.to_string(), sha.to_string()));
        }
    }
    best.map(|(_, t, s)| (t, s))
}

pub(crate) fn version_key(tag: &str) -> Vec<u64> {
    tag.trim_start_matches(['v', 'V']).split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}

/// The remote's target: (label, sha).
fn remote_target(src: &Source) -> Result<(String, String), String> {
    let repo = Path::new(&src.repo);
    if src.track == "tag" {
        let out = git(repo, &["ls-remote", "--tags", &src.remote])?;
        // Stay on the flavour of the tag checked out now (plain releases, -amd, ...).
        let here = git(repo, &["describe", "--exact-match", "--tags", "HEAD"]).ok().map(|t| flavour(&t));
        return newest_tag(&out, here.as_deref())
            .or_else(|| newest_tag(&out, None))
            .ok_or_else(|| "the remote has no release tags".into());
    }
    let branch = if src.branch.is_empty() { default_branch(src)? } else { src.branch.clone() };
    let out = git(repo, &["ls-remote", &src.remote, &format!("refs/heads/{branch}")])?;
    let sha = out.split('\t').next().filter(|s| s.len() >= 7).ok_or(format!("no branch {branch} on {}", src.remote))?;
    Ok((branch, sha.to_string()))
}

fn same_dir(a: &str, b: &str) -> bool {
    let n = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

fn default_branch(src: &Source) -> Result<String, String> {
    let out = git(Path::new(&src.repo), &["ls-remote", "--symref", &src.remote, "HEAD"])?;
    out.lines()
        .find_map(|l| l.strip_prefix("ref: refs/heads/").and_then(|r| r.split('\t').next()).map(str::to_string))
        .ok_or_else(|| "could not tell the remote's default branch".into())
}

/// Some(label) when the remote has something the local tree does not.
pub fn check(src: &Source) -> Result<Option<String>, String> {
    if src.track == "release" {
        let repo = net::release_repo(&src.repo).ok_or("the update address is not a project link")?;
        return Ok(net::release(&repo, None)?.map(|r| r.tag).filter(|t| *t != src.branch));
    }
    let (label, sha) = remote_target(src)?;
    let repo = Path::new(&src.repo);
    let have = git(repo, &["merge-base", "--is-ancestor", &sha, "HEAD"]).is_ok();
    Ok((!have).then(|| if src.track == "tag" { label } else { format!("{label} @ {}", &sha[..7.min(sha.len())]) }))
}

/// A new address for a build that came from a release download. `link` may be the project's page
/// or one of its release pages. It must have a release to take.
pub fn new_address(src: &Source, link: &str) -> Result<Source, String> {
    let (url, _) = crate::autobuild::split_link(link);
    let url = url.trim_end_matches('/').trim_end_matches(".git").to_string();
    let repo = net::release_repo(&url).ok_or("that isn't a project link: use https://site/owner/project")?;
    let rel = net::release(&repo, None)?.ok_or_else(|| format!("{repo} has no releases"))?;
    if !rel.assets.iter().any(|a| a.name.to_lowercase().ends_with(".zip")) {
        return Err(format!("{repo} {} has no zip to update from", rel.tag));
    }
    Ok(Source {
        repo: url,
        available: Some(rel.tag).filter(|t| *t != src.branch),
        last_error: None,
        last_check: Some(chrono::Utc::now().timestamp()),
        ..src.clone()
    })
}

/// A first address for a build that has none (added or installed by hand): the build counts as the release
/// whose tag matches its version, and updates take that release's zip. `link` as in [`new_address`].
pub fn first_address(version: Option<&str>, link: &str) -> Result<Source, String> {
    let (url, _) = crate::autobuild::split_link(link);
    let url = url.trim_end_matches('/').trim_end_matches(".git").to_string();
    let repo = net::release_repo(&url).ok_or("that isn't a project link: use https://site/owner/project")?;
    let rel = net::release(&repo, None)?.ok_or_else(|| format!("{repo} has no releases"))?;
    first_source(&url, version, &rel)
}

/// The tag a build of `version` has in releases tagged like `latest`, and the zip updates take.
fn first_source(url: &str, version: Option<&str>, latest: &net::Release) -> Result<Source, String> {
    let zips: Vec<&str> = latest.assets.iter().map(|a| a.name.as_str()).filter(|n| n.to_lowercase().ends_with(".zip")).collect();
    let zip = match zips.as_slice() {
        [] => return Err(format!("{} has no zip to update from", latest.tag)),
        [one] => *one,
        more => more.iter().find(|n| n.to_lowercase().contains("win64") || n.to_lowercase().contains("windows")).copied()
            .ok_or_else(|| format!("{} has several zips ({}): add the build from its release link instead", latest.tag, more.join(", ")))?,
    };
    let bare = |t: &str| t.trim().trim_start_matches(['v', 'V']).to_string();
    // Without a version the build is taken as older than every release, so the newest is offered.
    let tag = match version.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) if bare(v) == bare(&latest.tag) => latest.tag.clone(),
        Some(v) if latest.tag.starts_with(['v', 'V']) => format!("v{}", bare(v)),
        Some(v) => bare(v),
        None => String::new(),
    };
    let mut src = crate::runtimes::release_source(url, &tag, zip);
    src.available = Some(latest.tag.clone()).filter(|t| *t != tag);
    Ok(src)
}

/// Checks every fork with a source; returns true if anything changed.
pub fn check_all(state: &AppState) -> bool {
    let forks: Vec<(String, Source)> = {
        let lib = state.lib.lock().unwrap();
        lib.forks.iter().filter(|f| !f.pinned).filter_map(|f| f.source.clone().map(|s| (f.id.clone(), s))).collect()
    };
    let mut changed = false;
    for (id, src) in forks {
        let res = check(&src);
        let mut lib = state.lib.lock().unwrap();
        if let Some(s) = lib.forks.iter_mut().find(|f| f.id == id).and_then(|f| f.source.as_mut()) {
            s.last_check = Some(chrono::Utc::now().timestamp());
            match res {
                Ok(a) => {
                    changed |= s.available != a;
                    s.available = a;
                    s.last_error = None;
                }
                Err(e) => s.last_error = Some(e),
            }
        }
        let _ = store::save(&state.data_dir, &lib);
    }
    changed
}

pub(crate) fn run_streamed<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork_id: &str, repo: &Path, command: &str) -> Result<(), String> {
    let mut child = Command::new("cmd.exe")
        .raw_arg(format!("/d /s /c \"{command}\""))
        .current_dir(repo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("CARGO_TERM_COLOR", "never")
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn()
        .map_err(|e| format!("could not start the build: {e}"))?;
    let mut readers = vec![];
    for r in [child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let app = app.clone();
        let fork_id = fork_id.to_string();
        let state = state.clone();
        readers.push(thread::spawn(move || {
            let state = &*state;
            let mut batch = vec![];
            for l in BufReader::new(r).lines().map_while(Result::ok) {
                let t = crate::runner::strip_ansi(&l);
                if t.trim().is_empty() {
                    continue;
                }
                let lvl = if t.starts_with("error") { "error" } else if t.starts_with("warning") { "warn" } else { "info" };
                batch.push(Line { src: "launcher", lvl, text: t });
                if batch.len() >= 20 {
                    crate::runner::publish(&app, state, &fork_id, std::mem::take(&mut batch));
                }
            }
            if !batch.is_empty() {
                crate::runner::publish(&app, state, &fork_id, batch);
            }
        }));
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    for r in readers {
        let _ = r.join();
    }
    if status.success() { Ok(()) } else { Err(format!("the build failed (exit {})", status.code().unwrap_or(-1))) }
}

/// The other way to update: the new version becomes its own build and the old one stays as it is.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AsNew {
    pub name: String,
    pub carry_cache: bool,
}

/// Says what known error a failure looks like, so the console itself tells what to do.
pub(crate) fn explain<R: Runtime>(app: &AppHandle<R>, state: &AppState, console: &str, exit: Option<i32>, log: &str, crashes: &str) -> usize {
    let found = crate::knowledge::diagnose(exit, log, crashes);
    for f in &found {
        say(app, state, console, "error", format!("{}: {}", f.error.id, f.error.title));
        say(app, state, console, "info", format!("  {}", f.error.meaning));
        for x in &f.error.fixes {
            say(app, state, console, "info", format!("  → {x}"));
        }
        say(app, state, console, "info", format!("  source: {}", f.error.source));
    }
    if found.is_empty() {
        say(app, state, console, "warn", "No known cause matched. Troubleshoot > Copy report gives your agent everything it needs.");
    }
    say(app, state, console, "info", format!("Agents: MistLauncher.exe --doctor {console}, then skills/mist-troubleshooting/SKILL.md"));
    found.len()
}

/// What a console holds, as text.
pub(crate) fn console_text(state: &AppState, id: &str) -> String {
    crate::runner::history(state, id).into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n")
}

/// Starts an update in the background. Progress goes to the fork's console and as `update` events.
pub fn start<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork_id: &str, as_new: Option<AsNew>) -> Result<(), String> {
    if state.run.lock().unwrap().is_some() {
        return Err("stop the game first: no builds while you play".into());
    }
    {
        let mut u = state.updating.lock().unwrap();
        if let Some(other) = u.as_ref() {
            return Err(format!("{other} is already updating"));
        }
        *u = Some(fork_id.to_string());
    }
    let fork = state.lib.lock().unwrap().forks.iter().find(|f| f.id == fork_id).cloned();
    let Some(fork) = fork.filter(|f| f.source.is_some()) else {
        *state.updating.lock().unwrap() = None;
        return Err("this build has no source repo".into());
    };
    let app = app.clone();
    let state = state.clone();
    let _ = app.emit("update", UpdateEvent { fork_id: fork.id.clone(), phase: "running".into(), message: "Updating…".into() });
    thread::spawn(move || {
        let res = update(&app, &state, &fork, as_new.as_ref());
        *state.updating.lock().unwrap() = None;
        let (phase, message) = match &res {
            Ok(m) => ("done", m.clone()),
            Err(e) => ("failed", e.clone()),
        };
        say(&app, &state, &fork.id, if res.is_ok() { "info" } else { "error" }, format!("{} {message}", if res.is_ok() { "✓" } else { "✗" }));
        if res.is_err() {
            explain(&app, &state, &fork.id, None, &console_text(&state, &fork.id), "");
        }
        {
            let mut lib = state.lib.lock().unwrap();
            if let Some(s) = lib.forks.iter_mut().find(|f| f.id == fork.id).and_then(|f| f.source.as_mut()) {
                s.last_error = res.as_ref().err().cloned();
            }
            let _ = store::save(&state.data_dir, &lib);
        }
        let _ = app.emit("update", UpdateEvent { fork_id: fork.id.clone(), phase: phase.into(), message });
        let _ = app.emit("library-changed", ());
    });
    Ok(())
}

/// Folders of a build that belong to its past, not to a copy of it.
const NOT_COPIED: [&str; 6] = ["logs", "mods-backup", "update-backup", "save-backups", "settings-backups", "mods-loader.log"];

/// Copies a build's folder for a second version: settings, saves and mods come along; logs, kept
/// old exes and (if asked) the shader cache don't.
fn copy_build(from: &Path, to: &Path, cache: bool, exe: &Path) -> Result<(), String> {
    let stem = exe.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let exe_dir = exe.parent().unwrap_or(Path::new("")).to_path_buf();
    fn walk(from: &Path, to: &Path, rel: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<(), String> {
        fs::create_dir_all(to.join(rel)).map_err(|e| e.to_string())?;
        for e in fs::read_dir(from.join(rel)).map_err(|e| format!("{}: {e}", from.join(rel).display()))?.flatten() {
            let r = rel.join(e.file_name());
            if skip(&r) {
                continue;
            }
            if e.path().is_dir() {
                walk(from, to, &r, skip)?;
            } else {
                fs::copy(e.path(), to.join(&r)).map_err(|e| format!("{}: {e}", r.display()))?;
            }
        }
        Ok(())
    }
    walk(from, to, Path::new(""), &|r| {
        let n = r.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let top = r.components().count() == 1;
        let kept_old = r.parent() == Some(exe_dir.as_path()) && (n.starts_with("shader-replace-") || (n.starts_with(&format!("{stem}-")) && (n.ends_with(".exe") || n.ends_with(".pdb"))));
        (top && (NOT_COPIED.contains(&n.as_str()) || (n == "cache" && !cache))) || kept_old
    })
}

fn free_folder(fork: &Fork, name: &str) -> Result<PathBuf, String> {
    let folder = autobuild::folder_name(name)?;
    let dir = Path::new(&fork.path).parent().ok_or("the build sits at the top of a drive")?.join(folder);
    if dir.exists() { Err(format!("{} already exists: pick another name", dir.display())) } else { Ok(dir) }
}

/// Puts the new version in the library beside the old one, which stays at its version.
fn add_beside(state: &AppState, old: &Fork, mut new: Fork, name: &str) -> Result<(), String> {
    new.name = name.trim().into();
    crate::runner::deploy(&new.family, Path::new(&new.path))?;
    let mut lib = state.lib.lock().unwrap();
    if let Some(f) = lib.forks.iter_mut().find(|f| f.id == old.id) {
        f.pinned = true;
        if let Some(s) = f.source.as_mut() {
            s.available = None;
        }
    }
    let id = crate::insert_fork(&mut lib, new);
    lib.selected = Some(id);
    crate::art::assign_missing(&mut lib, &state.data_dir);
    store::save(&state.data_dir, &lib).map(|_| ())
}

/// The player's own files: an update from a release download never replaces these.
fn is_users(rel: &Path) -> bool {
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    ["data", "cache", "logs", "mods", "plugins", "mods-disabled"].contains(&first.as_str())
        || ["options.ini", "game-dir.txt", "cache-dir.txt", "bindings.ini", "controls.ini", "launcher.ini", "launcher-config.json", "vise.ini"].contains(&name.as_str())
}

/// BUILD.txt's first line in a build that came from a release download.
pub(crate) fn release_line(repo: &str, tag: &str, asset: &str) -> String {
    format!("{repo} {tag} from its release page, {asset}")
}

/// The project and version in a line `release_line` wrote. None for any other line: those are the player's.
fn label(line: &str) -> Option<(&str, &str)> {
    let (head, _) = line.trim_start_matches('\u{feff}').trim().split_once(" from its release page, ")?;
    head.split_once(' ').filter(|(r, tag)| r.contains('/') && !tag.is_empty() && !tag.contains(' '))
}

/// The version, when the line is about this repo.
fn label_tag(line: &str, repo: &str) -> Option<String> {
    label(line).filter(|(r, _)| r.eq_ignore_ascii_case(repo)).map(|(_, t)| t.to_string())
}

/// A line about this project, also from before it moved to another owner or site.
fn same_project(line: &str, repo: &str) -> bool {
    let name = |s: &str| s.rsplit('/').next().unwrap_or_default().to_lowercase();
    label(line).is_some_and(|(r, _)| name(r) == name(repo))
}

/// Puts `line` at the top of BUILD.txt, in place of an earlier one of ours. Everything else in it stays.
fn relabel(dir: &Path, repo: &str, line: &str) -> Result<(), String> {
    let p = dir.join("BUILD.txt");
    let old = match fs::read(&p) {
        Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("BUILD.txt: {e}")),
    };
    let (first, rest) = old.split_once('\n').unwrap_or((&old, ""));
    let rest = if same_project(first, repo) { rest } else { &old };
    store::write_atomic(&p, format!("{line}\r\n{rest}").as_bytes(), false).map_err(|e| format!("BUILD.txt: {e}"))
}

/// Before 0.1.3 an update left the old version in BUILD.txt. Corrects a line of ours that differs
/// from the version the library has on record, and returns the version it named.
pub(crate) fn repair_label(dir: &Path, src: &Source) -> Option<String> {
    if src.track != "release" || src.branch.is_empty() {
        return None;
    }
    let repo = net::release_repo(&src.repo)?;
    let text = String::from_utf8_lossy(&fs::read(dir.join("BUILD.txt")).ok()?).into_owned();
    let said = label_tag(text.lines().next()?, &repo).filter(|t| *t != src.branch)?;
    relabel(dir, &repo, &release_line(&repo, &src.branch, &src.artifact)).ok()?;
    Some(said)
}

/// A build named after its version (`Vodka 0.7.0`) follows it. Any other name stays as it is.
pub(crate) fn rename_version(name: &str, old: &str, new: &str) -> String {
    fn bare(t: &str) -> &str {
        t.strip_prefix(['v', 'V']).unwrap_or(t)
    }
    let (old, new) = (bare(old), bare(new));
    if old == new || !old.contains('.') || !old.starts_with(|c: char| c.is_ascii_digit()) || !new.starts_with(|c: char| c.is_ascii_digit()) {
        return name.into();
    }
    let mut out = String::new();
    let mut rest = name;
    while let Some(i) = rest.find(old) {
        let (head, tail) = (&rest[..i], &rest[i + old.len()..]);
        // Part of a longer version (10.7.0, 0.7.01, 0.7.0.1, 0.7.0-rc1) is another version.
        let before = if head.is_empty() { out.chars().last() } else { head.chars().last() };
        let mut after = tail.chars();
        let whole = !before.is_some_and(|c| c.is_ascii_digit() || c == '.')
            && match after.next() {
                Some('.' | '-') => !after.next().is_some_and(|c| c.is_ascii_alphanumeric()),
                c => !c.is_some_and(|c| c.is_ascii_alphanumeric()),
            };
        out.push_str(head);
        out.push_str(if whole { new } else { old });
        rest = tail;
    }
    out + rest
}

/// The files an update added, listed beside the ones it replaced: Roll back takes them out again.
fn added_list(keep: &Path) -> PathBuf {
    let mut n = keep.file_name().unwrap_or_default().to_os_string();
    n.push(".added.txt");
    keep.with_file_name(n)
}

/// Moves the files an update added out of the build, into `aside`. A list that points outside the
/// build, or at the player's own files, is not followed there.
fn take_out(list: &Path, dir: &Path, aside: &Path) -> Result<u32, String> {
    let Ok(text) = fs::read_to_string(list) else { return Ok(0) };
    let mut n = 0;
    for l in text.lines().filter(|l| !l.is_empty()) {
        let r = Path::new(l);
        let from = dir.join(r);
        if !r.components().all(|c| matches!(c, std::path::Component::Normal(_))) || is_users(r) || !from.is_file() {
            continue;
        }
        let to = aside.join(r);
        fs::create_dir_all(to.parent().unwrap_or(aside)).map_err(|e| e.to_string())?;
        fs::rename(&from, &to).map_err(|e| format!("{l}: {e}"))?;
        n += 1;
    }
    Ok(n)
}

/// Puts a package's files over a build. Every file it replaces moves to `keep` first; the ones
/// that weren't there are added to `added`.
fn install_over(pkg: &Path, rel: &Path, dir: &Path, keep: &Path, added: &mut Vec<PathBuf>) -> Result<u32, String> {
    let mut n = 0;
    for e in fs::read_dir(pkg.join(rel)).map_err(|e| e.to_string())?.flatten() {
        let r = rel.join(e.file_name());
        if e.path().is_dir() {
            n += install_over(pkg, &r, dir, keep, added)?;
            continue;
        }
        let dst = dir.join(&r);
        if dst.exists() {
            if is_users(&r) {
                continue;
            }
            let k = keep.join(&r);
            fs::create_dir_all(k.parent().unwrap_or(keep)).map_err(|e| e.to_string())?;
            fs::rename(&dst, &k).map_err(|e| format!("{}: {e}", r.display()))?;
        } else if !is_users(&r) {
            added.push(r.clone());
        }
        fs::create_dir_all(dst.parent().unwrap_or(dir)).map_err(|e| e.to_string())?;
        fs::copy(e.path(), &dst).map_err(|e| format!("{}: {e}", r.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Moves every file under `keep` back over the build.
fn put_back(keep: &Path, rel: &Path, dir: &Path) -> Result<(), String> {
    for e in fs::read_dir(keep.join(rel)).map_err(|e| e.to_string())?.flatten() {
        let r = rel.join(e.file_name());
        if e.path().is_dir() {
            put_back(keep, &r, dir)?;
        } else {
            fs::copy(e.path(), dir.join(&r)).map_err(|e| format!("{}: {e}", r.display()))?;
        }
    }
    Ok(())
}

/// The build's save, backed up before an update in place. If that fails, nothing is updated.
fn back_up_save(state: &AppState, fork: &Fork, to: &str, log: &dyn Fn(String)) -> Result<(), String> {
    let lib = state.lib.lock().unwrap().clone();
    if crate::saves::before_update(&state.data_dir, &lib, fork, to).map_err(|e| format!("{e}: nothing was updated"))? {
        log("the save is backed up (Saves tab)".into());
    }
    Ok(())
}

/// An update of a build that came from a release download.
fn update_release<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork: &Fork, src: &Source, as_new: Option<&AsNew>) -> Result<String, String> {
    let log = |t: String| say(app, state, &fork.id, "info", t);
    let repo = net::release_repo(&src.repo).ok_or("the update address is not a project link")?;
    let target = as_new.map(|n| free_folder(fork, &n.name)).transpose()?;
    let work = state.data_dir.join("downloads").join(&fork.id);
    let (rel, asset, pkg) = runtimes::fetch_package(&repo, None, None, &work, &log)?;
    let dir = PathBuf::from(&fork.path);
    let keep = dir.join("update-backup").join(&src.branch);
    // A package with its own version file says its version itself.
    let own_label = ["BUILD.txt", "VERSION"].iter().any(|f| pkg.join(f).is_file());
    let line = release_line(&repo, &rel.tag, &asset.name);
    let source = Source { previous: target.is_none().then(|| keep.to_string_lossy().into_owned()), ..runtimes::release_source(&src.repo, &rel.tag, &asset.name) };
    let msg = if let (Some(to), Some(n)) = (&target, as_new) {
        log(format!("copying {} to {}…", fork.name, to.display()));
        let exe = crate::mods::game_exe(fork).and_then(|e| e.strip_prefix(&dir).ok().map(Path::to_path_buf)).unwrap_or_default();
        let res = copy_build(&dir, to, n.carry_cache, &exe).and_then(|_| {
            let k = to.join("update-backup").join(&src.branch);
            install_over(&pkg, Path::new(""), to, &k, &mut vec![])?;
            let _ = fs::remove_dir_all(to.join("update-backup")); // the old build itself is the backup
            if !own_label {
                relabel(to, &repo, &line)?;
            }
            let mut f = crate::detect::detect(&to.to_string_lossy())?.fork;
            f.source = Some(source);
            f.default_mode = fork.default_mode.clone();
            runtimes::ensure_quietly(app, state, &fork.id, &f);
            add_beside(state, fork, f, &n.name)
        });
        if let Err(e) = res {
            let _ = fs::remove_dir_all(to);
            return Err(e);
        }
        format!("{} installed as a new build; {} stays as it was", rel.tag, fork.name)
    } else {
        back_up_save(state, fork, &rel.tag, &log)?;
        let list = added_list(&keep);
        let _ = fs::remove_dir_all(&keep);
        let _ = fs::remove_file(&list);
        let mut added = vec![];
        let res = install_over(&pkg, Path::new(""), &dir, &keep, &mut added).and_then(|n| {
            if !own_label {
                let k = keep.join("BUILD.txt");
                if dir.join("BUILD.txt").is_file() && !k.exists() {
                    fs::create_dir_all(&keep).and_then(|_| fs::copy(dir.join("BUILD.txt"), &k)).map_err(|e| format!("keeping BUILD.txt: {e}"))?;
                }
                relabel(&dir, &repo, &line)?;
            }
            Ok(n)
        });
        let names: Vec<String> = added.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        if !names.is_empty() {
            let _ = fs::create_dir_all(&keep);
            let _ = store::write_atomic(&list, names.join("\n").as_bytes(), false);
        }
        match res {
            Ok(n) => log(format!("{n} files installed; the ones replaced are in update-backup\\{}", src.branch)),
            Err(e) => {
                let back = take_out(&list, &dir, &dir.join("update-backup").join(format!("{}-removed", rel.tag))).and_then(|_| put_back(&keep, Path::new(""), &dir));
                return Err(format!("{e}: {}", if back.is_ok() { "the old version was put back" } else { "the old files are in update-backup" }));
            }
        }
        runtimes::ensure_quietly(app, state, &fork.id, fork);
        let mut lib = state.lib.lock().unwrap();
        if let Some(f) = lib.forks.iter_mut().find(|f| f.id == fork.id) {
            f.source = Some(source);
            f.name = rename_version(&f.name, &src.branch, &rel.tag);
            if let Ok(d) = crate::detect::detect(&fork.path) {
                f.version = d.fork.version.or(Some(rel.tag.clone()));
            }
        }
        let _ = store::save(&state.data_dir, &lib);
        format!("updated to {} (the old files are kept for Roll back)", rel.tag)
    };
    let _ = fs::remove_dir_all(&work);
    Ok(msg)
}

fn update<R: Runtime>(app: &AppHandle<R>, state: &Arc<AppState>, fork: &Fork, as_new: Option<&AsNew>) -> Result<String, String> {
    let src = fork.source.clone().unwrap();
    if src.track == "release" {
        return update_release(app, state, fork, &src, as_new);
    }
    // A build that lives in its own source folder (Darner): the new one is a fresh clone.
    if let Some(n) = as_new.filter(|_| same_dir(&src.repo, &fork.path)) {
        free_folder(fork, &n.name)?;
        let (label, _) = remote_target(&src)?;
        let url = git(Path::new(&src.repo), &["remote", "get-url", &src.remote])?;
        let root = Path::new(&fork.path).parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
        let req = autobuild::Request { url, git_ref: label, name: n.name.clone(), root, template: None, carry_cache: n.carry_cache, carry_save: true, method: "source".into(), asset: None };
        let (_, msg) = autobuild::run(app, state, &req, &fork.id)?;
        let mut lib = state.lib.lock().unwrap();
        if let Some(f) = lib.forks.iter_mut().find(|f| f.id == fork.id) {
            f.pinned = true;
            if let Some(s) = f.source.as_mut() {
                s.available = None;
            }
        }
        let _ = store::save(&state.data_dir, &lib);
        return Ok(format!("{msg}; {} stays as it was", fork.name));
    }
    let target = as_new.map(|n| free_folder(fork, &n.name)).transpose()?;
    let repo = PathBuf::from(&src.repo);
    let log = |t: String| say(app, state, &fork.id, "info", t);

    log(format!("⟳ updating {} from {} ({})", fork.name, src.repo, src.remote));
    let dirty = git(&repo, &["status", "--porcelain", "--untracked-files=no"])?;
    if !dirty.is_empty() {
        return Err(format!("the source has uncommitted changes: commit or stash them in {}, then update", src.repo));
    }
    let old = git(&repo, &["rev-parse", "HEAD"])?;
    let old_short = old[..7.min(old.len())].to_string();
    let branch = git(&repo, &["symbolic-ref", "-q", "--short", "HEAD"]).ok();
    let (label, _) = remote_target(&src)?;

    log(format!("fetching {label}…"));
    if src.track == "tag" {
        git(&repo, &["fetch", "--no-tags", &src.remote, "tag", &label])?;
        git(&repo, &["checkout", "--detach", &format!("refs/tags/{label}")])?;
    } else {
        git(&repo, &["fetch", &src.remote, &label])?;
        match &branch {
            Some(b) => {
                log(format!("putting {b}'s own commits on top of {label}…"));
                if let Err(e) = git(&repo, &["rebase", "FETCH_HEAD"]) {
                    let _ = git(&repo, &["rebase", "--abort"]);
                    let why = e.lines().map(|l| l.rsplit('\r').next().unwrap_or(l)).find(|l| l.contains("CONFLICT") || l.starts_with("error")).unwrap_or("");
                    return Err(format!("your commits on {b} clash with the new upstream code: nothing changed, the old build stays ({})", why.trim()));
                }
            }
            None => {
                git(&repo, &["checkout", "--detach", "FETCH_HEAD"])?;
            }
        }
    }
    let new = git(&repo, &["rev-parse", "--short", "HEAD"])?;
    if new == old_short {
        return Ok("already up to date".into());
    }

    // Keep the current exe before the build can touch it (Darner builds in place).
    let dest = Path::new(&fork.path).join(&src.dest);
    let backup = dest.with_file_name(format!(
        "{}-{old_short}.{}",
        dest.file_stem().unwrap_or_default().to_string_lossy(),
        dest.extension().unwrap_or_default().to_string_lossy()
    ));
    if target.is_none() && dest.is_file() && !backup.exists() {
        fs::copy(&dest, &backup).map_err(|e| format!("keeping the old exe: {e}"))?;
    }

    log(format!("building {new} at low priority: {}", src.build));
    if let Err(e) = run_streamed(app, state, &fork.id, &repo, &src.build) {
        let back = match &branch {
            Some(_) => git(&repo, &["reset", "--keep", &old]),
            None => git(&repo, &["checkout", "--detach", &old]),
        };
        let note = if back.is_ok() { "source put back" } else { "source left at the new code" };
        return Err(format!("{e}: {note}, the old build stays"));
    }

    // As a new build: from here on everything goes into a copy of the folder.
    let old_dir = PathBuf::from(&fork.path);
    let dir = target.clone().unwrap_or_else(|| old_dir.clone());
    if let (Some(to), Some(n)) = (&target, as_new) {
        log(format!("copying {} to {}…", fork.name, to.display()));
        if let Err(e) = copy_build(&old_dir, to, n.carry_cache, Path::new(&src.dest)) {
            let _ = fs::remove_dir_all(to);
            return Err(e);
        }
    }
    if target.is_none() {
        back_up_save(state, fork, &new, &log)?;
    }
    let dest = dir.join(&src.dest);
    let built = repo.join(&src.artifact);
    if built != dest {
        fs::copy(&built, &dest).map_err(|e| format!("installing the new exe: {e}"))?;
        let pdb = built.with_extension("pdb");
        if pdb.is_file() {
            let _ = fs::copy(&pdb, dest.with_extension("pdb"));
        }
    }
    // larp's replacement shaders belong to the build that compiled them: install them with the exe,
    // keeping the old set beside it for Roll back.
    if let Some(msg) = install_shader_replace(&repo, &dest, if target.is_some() { "" } else { &old_short })? {
        log(msg);
    }

    // BUILD.txt's first line is the version the library shows.
    let what = branch.clone().unwrap_or_else(|| label.clone());
    let line = format!(
        "{} {what}: updated by Mist Launcher {}, at {new} (was {old_short}), source {}",
        Path::new(&src.dest).file_name().unwrap_or_default().to_string_lossy(),
        chrono::Local::now().format("%Y-%m-%d %H:%M"),
        src.repo
    );
    let build_txt = dir.join("BUILD.txt");
    if build_txt.is_file() {
        let old_text = fs::read_to_string(&build_txt).unwrap_or_default();
        let _ = store::write_atomic(&build_txt, format!("{line}\r\n{}", old_text.trim_start_matches('\u{feff}')).as_bytes(), false);
    }
    if let (Some(to), Some(n)) = (&target, as_new) {
        let mut f = crate::detect::detect(&to.to_string_lossy())?.fork;
        f.default_mode = fork.default_mode.clone();
        f.source = Some(Source { available: None, previous: None, last_error: None, last_check: Some(chrono::Utc::now().timestamp()), ..src.clone() });
        add_beside(state, fork, f, &n.name)?;
        return Ok(format!("{new} installed as a new build; {} stays as it was", fork.name));
    }
    {
        let mut lib = state.lib.lock().unwrap();
        if let Some(f) = lib.forks.iter_mut().find(|f| f.id == fork.id) {
            if build_txt.is_file() || f.family == "darner" {
                f.version = Some(if f.family == "darner" { format!("{what} @ {new}") } else { line.clone() });
            }
            if let Some(s) = f.source.as_mut() {
                s.available = None;
                s.previous = Some(backup.to_string_lossy().into_owned());
                s.last_check = Some(chrono::Utc::now().timestamp());
            }
        }
        let _ = store::save(&state.data_dir, &lib);
    }
    Ok(format!("updated to {new} (old exe kept as {})", backup.file_name().unwrap_or_default().to_string_lossy()))
}

/// Copies `<repo>\target\shader-replace` over the exe's `shader-replace`, keeping the old one as
/// `shader-replace-<tag>` (when `tag` is given). Nothing to do for builds that make none.
pub(crate) fn install_shader_replace(repo: &Path, exe: &Path, tag: &str) -> Result<Option<String>, String> {
    let built = repo.join("target").join("shader-replace");
    let Some(bin) = exe.parent() else { return Ok(None) };
    if !built.is_dir() || bin.starts_with(repo.join("target")) {
        return Ok(None);
    }
    let dst = bin.join("shader-replace");
    if dst.is_dir() {
        if tag.is_empty() {
            fs::remove_dir_all(&dst).map_err(|e| format!("clearing the old replacement shaders: {e}"))?;
        } else {
            let keep = bin.join(format!("shader-replace-{tag}"));
            if keep.exists() {
                let _ = fs::remove_dir_all(&keep);
            }
            fs::rename(&dst, &keep).map_err(|e| format!("keeping the old replacement shaders: {e}"))?;
        }
    }
    let n = crate::saves::copy_tree_count(&built, &dst).map_err(|e| format!("installing the replacement shaders: {e}"))?;
    Ok(Some(format!(r"replacement shaders: {n} files from target\shader-replace")))
}

/// Puts the exe the last update replaced back.
pub fn rollback(state: &AppState, fork_id: &str) -> Result<String, String> {
    if state.run.lock().unwrap().is_some() || state.updating.lock().unwrap().is_some() {
        return Err("stop the game or wait for the update first".into());
    }
    let mut lib = state.lib.lock().unwrap();
    let f = lib.forks.iter_mut().find(|f| f.id == fork_id).ok_or("no such build")?;
    let src = f.source.as_mut().ok_or("no source")?;
    let prev = PathBuf::from(src.previous.clone().ok_or("no earlier build kept")?);
    if src.track == "release" && prev.is_dir() {
        let dir = PathBuf::from(&f.path);
        let tag = prev.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // What the update added goes first: a newer file left among the old ones can be picked up by the old exe.
        let list = added_list(&prev);
        take_out(&list, &dir, &prev.with_file_name(format!("{}-removed", src.branch)))?;
        put_back(&prev, Path::new(""), &dir)?;
        let _ = fs::remove_file(&list);
        f.name = rename_version(&f.name, &src.branch, &tag);
        src.branch = tag.clone();
        src.previous = None;
        repair_label(&dir, src); // updates before 0.1.3 kept no BUILD.txt
        f.version = crate::detect::detect(&f.path).ok().and_then(|d| d.fork.version).or(Some(tag.clone()));
        let _ = store::save(&state.data_dir, &lib);
        return Ok(format!("rolled back to {tag}"));
    }
    if !prev.is_file() {
        return Err(format!("{} is gone", prev.display()));
    }
    let dest = Path::new(&f.path).join(&src.dest);
    let aside = dest.with_file_name(format!(
        "{}-rolled-back-{}.{}",
        dest.file_stem().unwrap_or_default().to_string_lossy(),
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        dest.extension().unwrap_or_default().to_string_lossy()
    ));
    if dest.is_file() {
        fs::rename(&dest, &aside).map_err(|e| e.to_string())?;
    }
    fs::copy(&prev, &dest).map_err(|e| e.to_string())?;
    // The old build's replacement shaders, kept by the update as shader-replace-<sha>.
    if let Some(sha) = prev.file_stem().and_then(|s| s.to_str()).and_then(|s| s.rsplit('-').next()) {
        let bin = dest.parent().unwrap_or(Path::new("."));
        let kept = bin.join(format!("shader-replace-{sha}"));
        if kept.is_dir() {
            let cur = bin.join("shader-replace");
            let _ = fs::rename(&cur, bin.join(format!("shader-replace-rolled-back-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"))));
            let _ = fs::rename(&kept, &cur);
        }
    }
    src.previous = None;
    let msg = format!("rolled back to {} (the newer exe is kept as {})", prev.file_name().unwrap_or_default().to_string_lossy(), aside.file_name().unwrap_or_default().to_string_lossy());
    let _ = store::save(&state.data_dir, &lib);
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_address_matches_the_build_to_a_release() {
        let rel = |tag: &str, names: &[&str]| net::Release {
            tag: tag.into(),
            page: String::new(),
            notes: String::new(),
            assets: names.iter().map(|n| net::Asset { name: n.to_string(), url: String::new(), size: 1, sha256: None }).collect(),
        };
        let url = "https://example.org/owner/game";
        let s = first_source(url, Some("1.2.0"), &rel("v1.2.0", &["game-win64.zip", "notes.txt"])).unwrap();
        assert_eq!((s.track.as_str(), s.branch.as_str(), s.artifact.as_str(), s.available.as_deref()), ("release", "v1.2.0", "game-win64.zip", None));
        let s = first_source(url, Some("1.1.0"), &rel("v1.2.0", &["game-win64.zip"])).unwrap();
        assert_eq!((s.branch.as_str(), s.available.as_deref()), ("v1.1.0", Some("v1.2.0")));
        let s = first_source(url, Some("v2.0"), &rel("2.1", &["a.zip"])).unwrap();
        assert_eq!((s.branch.as_str(), s.available.as_deref()), ("2.0", Some("2.1")));
        let s = first_source(url, None, &rel("v3", &["game-linux.zip", "game-windows.zip"])).unwrap();
        assert_eq!((s.branch.as_str(), s.artifact.as_str(), s.available.as_deref()), ("", "game-windows.zip", Some("v3")));
        assert!(first_source(url, Some("1"), &rel("v1", &["src.tar.gz"])).is_err());
        assert!(first_source(url, Some("1"), &rel("v1", &["a.zip", "b.zip"])).is_err());
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mist-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn repo(dir: &Path, tag: Option<&str>) {
        fs::create_dir_all(dir.join("apps").join("larp")).unwrap();
        fs::write(dir.join("apps/larp/Cargo.toml"), "").unwrap();
        let g = |a: &[&str]| git(dir, a).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["-c", "user.email=t@t", "-c", "user.name=t", "add", "."]);
        g(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "one"]);
        g(&["remote", "add", "origin", "https://example.invalid/x.git"]);
        if let Some(t) = tag {
            g(&["tag", t]);
            g(&["-c", "advice.detachedHead=false", "checkout", "-q", "--detach", t]);
        }
    }

    #[test]
    fn source_from_build_txt() {
        let root = temp("src");
        let (src, pkg) = (root.join("larp-src"), root.join("Larp"));
        repo(&src, Some("v1.0.0"));
        fs::create_dir_all(&pkg).unwrap();
        assert!(detect_source(&pkg, "larp").is_none(), "no BUILD.txt, nothing to follow");
        fs::write(pkg.join("BUILD.txt"), format!("larp v1.0.0\r\nsource: {}, tag v1.0.0\r\n", src.display())).unwrap();
        let s = detect_source(&pkg, "larp").unwrap();
        assert_eq!((s.track.as_str(), s.build.as_str(), s.dest.as_str()), ("tag", "cargo build --release -p larp", r"bin\larp.exe"));
        let _ = fs::remove_dir_all(&root);
    }

    /// A VODKA package (vodka.exe at its root): detected, linked to its source, its scripts written.
    #[test]
    fn detects_vodka() {
        let root = temp("vodka");
        let (src, pkg, game) = (root.join("vodka-src"), root.join("Vodka"), root.join("game"));
        repo(&src, None);
        for d in [pkg.join("shader-replace"), game.clone()] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(pkg.join("vodka.exe"), "").unwrap();
        fs::write(game.join("game_scarlett_master.exe"), "").unwrap();
        fs::write(pkg.join("game-dir.txt"), game.to_string_lossy().as_bytes()).unwrap();
        fs::write(pkg.join("BUILD.txt"), format!("vodka\r\nsource {}\r\n", src.display())).unwrap();
        fs::write(pkg.join("series-x.cmd"), "rem my own\r\n").unwrap();
        fs::write(pkg.join("series-s.cmd"), "rem fork-launcher-vodka: from the launcher's earlier name\r\n").unwrap();
        let d = crate::detect::detect(&pkg.to_string_lossy()).unwrap();
        assert_eq!((d.fork.family.as_str(), d.fork.default_mode.as_str()), ("vodka", "series-s"));
        assert_eq!(d.fork.game_dir.as_deref(), Some(&*game.to_string_lossy()));
        let s = detect_source(&pkg, "vodka").unwrap();
        assert_eq!((s.track.as_str(), s.dest.as_str(), s.build.as_str()), ("branch", "vodka.exe", VODKA_BUILD));
        crate::runner::preflight(&d.fork).unwrap();
        crate::runner::deploy_vodka(&pkg).unwrap();
        let s = fs::read_to_string(pkg.join("series-s.cmd")).unwrap();
        assert!(s.contains("launch-vodka.ps1\" -SeriesS") && s.contains("rem mist-launcher-vodka"), "{s}");
        assert_eq!(fs::read_to_string(pkg.join("series-x.cmd")).unwrap(), "rem my own\r\n", "a user's own .cmd is left alone");
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod flow_tests {
    use super::*;
    use crate::store::{Library, Mode};

    fn sh(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").arg("-C").arg(dir).args(args).creation_flags(CREATE_NO_WINDOW).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    }

    /// Throwaway upstream + clone with its own commit: update keeps the commit, builds, installs,
    /// backs up; a clash changes nothing.
    #[test]
    fn update_rebases_builds_installs_and_refuses_clash() {
        let root = std::env::temp_dir().join(format!("fl-upd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (up, repo, fork_dir) = (root.join("up"), root.join("repo"), root.join("fork"));
        fs::create_dir_all(&up).unwrap();
        fs::create_dir_all(fork_dir.join("bin")).unwrap();
        sh(&up, &["init", "-q", "-b", "main"]);
        sh(&up, &["config", "user.email", "t@t"]);
        sh(&up, &["config", "user.name", "t"]);
        fs::write(up.join("code.txt"), "v1\n").unwrap();
        fs::write(up.join("shared.txt"), "base\n").unwrap();
        sh(&up, &["add", "."]);
        sh(&up, &["commit", "-qm", "v1"]);
        sh(&root, &["clone", "-q", up.to_str().unwrap(), repo.to_str().unwrap()]);
        sh(&repo, &["config", "user.email", "t@t"]);
        sh(&repo, &["config", "user.name", "t"]);
        sh(&repo, &["checkout", "-qb", "perf"]);
        fs::write(repo.join("mine.txt"), "my tuning\n").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "my perf commit"]);
        fs::write(fork_dir.join("bin/larp.exe"), "OLD").unwrap();
        fs::write(fork_dir.join("BUILD.txt"), "old build line\r\n").unwrap();
        // upstream moves on
        fs::write(up.join("code.txt"), "v2\n").unwrap();
        sh(&up, &["commit", "-qam", "v2"]);

        let src = Source {
            repo: repo.to_string_lossy().into(),
            remote: "origin".into(),
            track: "branch".into(),
            branch: String::new(),
            build: r"mkdir out 2>nul & copy /y code.txt out\larp.exe >nul".into(),
            artifact: r"out\larp.exe".into(),
            dest: r"bin\larp.exe".into(),
            ..Default::default()
        };
        assert!(check(&src).unwrap().is_some(), "update seen");
        let fork = Fork {
            id: "f".into(), name: "f".into(), path: fork_dir.to_string_lossy().into(), family: "larp".into(), version: None,
            modes: vec![Mode { id: "s".into(), label: "S".into(), script: "s.cmd".into(), hint: "".into() }], default_mode: "s".into(),
            log_path: None, data_dir: None, game_dir: None, icon: None, background: None, playtime_secs: 0, last_played: None,
            added: 0, favorite: false, intro: false, placeholder: None, save_separate: false, source: Some(src.clone()), pinned: false,
        };
        let app = tauri::test::mock_app();
        let state = Arc::new(AppState::new(root.join("data"), Library { version: 1, forks: vec![fork.clone()], selected: None, settings: Default::default() }));

        let msg = update(app.handle(), &state, &fork, None).unwrap();
        println!("{msg}");
        assert!(msg.starts_with("updated to"));
        assert_eq!(fs::read_to_string(fork_dir.join("bin/larp.exe")).unwrap().trim(), "v2", "new exe installed");
        assert!(fs::read_to_string(repo.join("mine.txt")).is_ok(), "own commit kept");
        assert_eq!(git(&repo, &["log", "-1", "--format=%s"]).unwrap(), "my perf commit", "own commit on top");
        let backup = state.lib.lock().unwrap().forks[0].source.as_ref().unwrap().previous.clone().unwrap();
        assert_eq!(fs::read_to_string(&backup).unwrap(), "OLD", "old exe kept");
        assert!(fs::read_to_string(fork_dir.join("BUILD.txt")).unwrap().starts_with("larp.exe perf: updated by Mist Launcher"));
        assert!(check(&src).unwrap().is_none(), "up to date after");

        // Roll back puts the old exe back.
        rollback(&state, "f").unwrap();
        assert_eq!(fs::read_to_string(fork_dir.join("bin/larp.exe")).unwrap(), "OLD");

        // Clash: both change shared.txt. Nothing may change.
        fs::write(repo.join("shared.txt"), "mine\n").unwrap();
        sh(&repo, &["commit", "-qam", "mine shared"]);
        fs::write(up.join("shared.txt"), "theirs\n").unwrap();
        sh(&up, &["commit", "-qam", "theirs shared"]);
        let head = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        let err = update(app.handle(), &state, &fork, None).unwrap_err();
        println!("{err}");
        assert!(err.contains("clash"));
        assert_eq!(git(&repo, &["rev-parse", "HEAD"]).unwrap(), head, "source untouched");
        assert!(git(&repo, &["status", "--porcelain", "--untracked-files=no"]).unwrap().is_empty(), "no rebase left half done");
        assert!(!repo.join(".git/rebase-merge").exists(), "rebase aborted");
        assert_eq!(fs::read_to_string(fork_dir.join("bin/larp.exe")).unwrap(), "OLD", "exe untouched");

        // Failed build: source put back, exe untouched.
        sh(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
        let mut bad = fork.clone();
        bad.source.as_mut().unwrap().build = "exit 1".into();
        let head = git(&repo, &["rev-parse", "HEAD"]).unwrap();
        let err = update(app.handle(), &state, &bad, None).unwrap_err();
        println!("{err}");
        assert!(err.contains("build failed") && err.contains("source put back"));
        assert_eq!(git(&repo, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(fs::read_to_string(fork_dir.join("bin/larp.exe")).unwrap(), "OLD");
        let _ = fs::remove_dir_all(&root);
    }

    /// "Install as a new build": the old folder, exe and settings stay exactly as they were.
    #[test]
    fn update_as_a_new_build_leaves_the_old_one() {
        let root = std::env::temp_dir().join(format!("mist-asnew-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (up, repo, old) = (root.join("up"), root.join("repo"), root.join("Larp-One"));
        for d in [up.clone(), old.join("bin/shader-replace-abc"), old.join("data/7952987A/saves"), old.join("cache"), old.join("logs")] {
            fs::create_dir_all(d).unwrap();
        }
        sh(&up, &["init", "-q", "-b", "main"]);
        sh(&up, &["config", "user.email", "t@t"]);
        sh(&up, &["config", "user.name", "t"]);
        fs::write(up.join("code.txt"), "v1\n").unwrap();
        sh(&up, &["add", "."]);
        sh(&up, &["commit", "-qm", "v1"]);
        sh(&root, &["clone", "-q", up.to_str().unwrap(), repo.to_str().unwrap()]);
        for (f, s) in [("bin/larp.exe", "OLD"), ("bin/larp-abc.exe", "older"), ("series-s.cmd", "x"), ("options.ini", "stream_budget = 1\r\n"), ("BUILD.txt", "one\r\n"), ("data/7952987A/saves/s1", "save"), ("cache/big", "c"), ("logs/play.log", "l")] {
            fs::write(old.join(f), s).unwrap();
        }
        fs::write(up.join("code.txt"), "v2\n").unwrap();
        sh(&up, &["commit", "-qam", "v2"]);
        let mut fork = crate::detect::detect(old.to_str().unwrap()).unwrap().fork;
        fork.source = Some(Source {
            repo: repo.to_string_lossy().into(),
            remote: "origin".into(),
            track: "branch".into(),
            build: r"mkdir out 2>nul & copy /y code.txt out\larp.exe >nul".into(),
            artifact: r"out\larp.exe".into(),
            dest: r"bin\larp.exe".into(),
            ..Default::default()
        });
        let app = tauri::test::mock_app();
        let state = Arc::new(AppState::new(root.join("data"), Library { version: 1, forks: vec![fork.clone()], selected: None, settings: Default::default() }));
        let taken = AsNew { name: "Larp One".into(), carry_cache: false };
        assert!(update(app.handle(), &state, &fork, Some(&taken)).unwrap_err().contains("already exists"));
        update(app.handle(), &state, &fork, Some(&AsNew { name: "Larp Two".into(), carry_cache: false })).unwrap();

        let new = root.join("Larp-Two");
        assert_eq!(fs::read_to_string(new.join("bin/larp.exe")).unwrap().trim(), "v2");
        assert_eq!(fs::read_to_string(new.join("data/7952987A/saves/s1")).unwrap(), "save");
        assert!(new.join("options.ini").is_file());
        assert!(!new.join("cache").exists() && !new.join("logs").exists() && !new.join("bin/larp-abc.exe").exists() && !new.join("bin/shader-replace-abc").exists());
        assert_eq!(fs::read_to_string(old.join("bin/larp.exe")).unwrap(), "OLD");
        assert_eq!(fs::read_to_string(old.join("BUILD.txt")).unwrap(), "one\r\n");
        assert!(old.join("cache/big").is_file());
        let lib = state.lib.lock().unwrap().clone();
        assert_eq!(lib.forks.len(), 2);
        assert!(lib.forks[0].pinned && !lib.forks[1].pinned && lib.forks[1].name == "Larp Two" && lib.selected.as_deref() == Some(lib.forks[1].id.as_str()));
        let _ = fs::remove_dir_all(&root);
    }

    /// A release package goes over a build without touching the player's files, and comes off again.
    #[test]
    fn release_package_over_a_build_and_back() {
        let root = std::env::temp_dir().join(format!("mist-over-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let put = |p: &str, s: &str| {
            fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            fs::write(root.join(p), s).unwrap();
        };
        for (p, s) in [("b/bin/larp.exe", "1"), ("b/options.ini", "mine"), ("b/data/x/save", "mine"), ("p/bin/larp.exe", "2"), ("p/options.ini", "theirs"), ("p/data/x/save", "theirs"), ("p/bin/new.dll", "n")] {
            put(p, s);
        }
        let (b, keep) = (root.join("b"), root.join("b/update-backup/v1"));
        let mut added = vec![];
        assert_eq!(install_over(&root.join("p"), Path::new(""), &b, &keep, &mut added).unwrap(), 2);
        assert_eq!(added, [PathBuf::from(r"bin\new.dll")], "only what wasn't there");
        let get = |p: &str| fs::read_to_string(b.join(p)).unwrap();
        assert_eq!((get("bin/larp.exe"), get("options.ini"), get("data/x/save"), get("bin/new.dll")), ("2".into(), "mine".into(), "mine".into(), "n".into()));
        put_back(&keep, Path::new(""), &b).unwrap();
        assert_eq!(get("bin/larp.exe"), "1");
        let _ = fs::remove_dir_all(&root);
    }

    fn release_build(root: &Path, files: &[(&str, &str)], branch: &str, name: &str) -> (Arc<AppState>, PathBuf) {
        let _ = fs::remove_dir_all(root);
        let dir = root.join("Vodka-0.7.0");
        for (p, s) in files {
            fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
            fs::write(dir.join(p), s).unwrap();
        }
        let mut f = crate::detect::detect(dir.to_str().unwrap()).unwrap().fork;
        f.id = "v".into();
        f.name = name.into();
        f.source = Some(runtimes::release_source("https://github.com/o/vodka", branch, "vodka-win64.zip"));
        (Arc::new(AppState::new(root.join("data"), Library { version: 1, forks: vec![f], selected: None, settings: Default::default() })), dir)
    }

    #[test]
    fn names_follow_only_their_own_version() {
        for (name, want) in [
            ("Vodka 0.7.0", "Vodka 0.7.2"),
            ("Vodka v0.7.0 (mine)", "Vodka v0.7.2 (mine)"),
            ("Vodka-0.7.0", "Vodka-0.7.2"),
            ("My vodka", "My vodka"),
            ("Vodka 10.7.0", "Vodka 10.7.0"),
            ("Vodka 0.7.01", "Vodka 0.7.01"),
            ("Vodka 0.7.0.1", "Vodka 0.7.0.1"),
            ("Vodka 0.7.0-rc1", "Vodka 0.7.0-rc1"),
            ("0.7.00.7.0", "0.7.00.7.0"),
        ] {
            assert_eq!(rename_version(name, "v0.7.0", "v0.7.2"), want);
        }
        assert_eq!(rename_version("Build 7", "7", "8"), "Build 7", "a plain number is not a version");
        assert_eq!(rename_version("Vodka 0.7.0", "v0.7.0", "nightly"), "Vodka 0.7.0");
    }

    /// A label left behind by 0.1.2 is corrected at the start; one the player wrote is not.
    #[test]
    fn stale_labels_are_repaired_and_own_ones_kept() {
        let root = std::env::temp_dir().join(format!("mist-label-{}", std::process::id()));
        let (state, dir) = release_build(&root, &[("vodka.exe", "3"), ("BUILD.txt", "o/vodka v0.7.0 from its release page, vodka-win64.zip\r\nmy note\r\n")], "v0.7.3", "Vodka 0.7.2");
        state.lib.lock().unwrap().forks[0].source.as_mut().unwrap().previous = Some(dir.join("update-backup").join("v0.7.2").to_string_lossy().into());
        assert!(crate::refresh_forks(&state));
        let f = state.lib.lock().unwrap().forks[0].clone();
        assert_eq!((f.name.as_str(), f.version.as_deref()), ("Vodka 0.7.3", Some("o/vodka v0.7.3 from its release page, vodka-win64.zip")));
        assert_eq!(fs::read_to_string(dir.join("BUILD.txt")).unwrap(), "o/vodka v0.7.3 from its release page, vodka-win64.zip\r\nmy note\r\n");

        // A name given back by hand stays: only a wrong label sets off the repair.
        state.lib.lock().unwrap().forks[0].name = "Vodka 0.7.2".into();
        crate::refresh_forks(&state);
        assert_eq!(state.lib.lock().unwrap().forks[0].name, "Vodka 0.7.2");
        for own in ["VODKA - mine, v0.7.0\r\n", "other/vodka v0.7.0 from its release page, x.zip\r\n"] {
            fs::write(dir.join("BUILD.txt"), own).unwrap();
            crate::refresh_forks(&state);
            assert_eq!(fs::read_to_string(dir.join("BUILD.txt")).unwrap(), own);
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// Roll back gives the old files, label and name back, takes out what the update added, and
    /// leaves the player's files and anything outside the build alone.
    #[test]
    fn roll_back_of_a_release_leaves_nothing_of_the_new_one() {
        let root = std::env::temp_dir().join(format!("mist-back-{}", std::process::id()));
        let (state, dir) = release_build(&root, &[
            ("vodka.exe", "new"), ("shader-replace/a.cbvs", "new"), ("mods/my.dll", "mine"),
            ("BUILD.txt", "o/vodka v0.7.2 from its release page, vodka-win64.zip\r\n"),
            ("update-backup/v0.7.0/vodka.exe", "old"),
            ("update-backup/v0.7.0/BUILD.txt", "o/vodka v0.7.0 from its release page, vodka-win64.zip\r\n"),
            ("update-backup/v0.7.0.added.txt", "shader-replace\\a.cbvs\nmods\\my.dll\n..\\outside.txt\n"),
        ], "v0.7.2", "Vodka 0.7.2");
        fs::write(root.join("outside.txt"), "x").unwrap();
        state.lib.lock().unwrap().forks[0].source.as_mut().unwrap().previous = Some(dir.join("update-backup").join("v0.7.0").to_string_lossy().into());
        rollback(&state, "v").unwrap();
        let f = state.lib.lock().unwrap().forks[0].clone();
        assert_eq!((f.name.as_str(), f.source.unwrap().branch.as_str()), ("Vodka 0.7.0", "v0.7.0"));
        assert!(f.version.unwrap().starts_with("o/vodka v0.7.0 "));
        assert_eq!(fs::read_to_string(dir.join("vodka.exe")).unwrap(), "old");
        assert!(!dir.join("shader-replace/a.cbvs").exists() && dir.join("update-backup/v0.7.2-removed/shader-replace/a.cbvs").is_file());
        assert!(dir.join("mods/my.dll").is_file() && root.join("outside.txt").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    /// The whole way with VODKA's real download: in place, back, and as a new build.
    #[test]
    #[ignore]
    fn real_release_update() {
        let root = std::env::temp_dir().join(format!("mist-real-upd-{}", std::process::id()));
        // MIST_TEST_REPO: another address of the project; the build still has the old one's label.
        let url = std::env::var("MIST_TEST_REPO").unwrap_or_else(|_| "https://github.com/skuza-oss/vodka".into());
        let repo = net::release_repo(&url).unwrap();
        let label = "skuza-oss/vodka v0.0.1 from its release page, vodka-win64.zip\r\n";
        let (state, dir) = release_build(&root, &[
            ("vodka.exe", "old"), ("BUILD.txt", label), ("bindings.ini", "mine"), ("mods/my.dll", "mine"), ("cache/c", "c"),
            ("data/7952987A/saves/s1", "save"),
        ], "v0.0.1", "Vodka 0.0.1");
        for f in runtimes::missing(&state.lib.lock().unwrap().forks[0]) {
            println!("missing in the test build: {f}");
        }
        state.lib.lock().unwrap().forks[0].source = Some(new_address(&runtimes::release_source("https://github.com/skuza-oss/vodka", "v0.0.1", "vodka-win64.zip"), &format!("{url}/releases")).unwrap());
        let app = tauri::test::mock_app();
        // MIST_TEST_ZIP: the package, already downloaded (its checksum is still checked).
        let seed = || {
            if let Ok(z) = std::env::var("MIST_TEST_ZIP") {
                let d = state.data_dir.join("downloads").join("v");
                fs::create_dir_all(&d).unwrap();
                fs::copy(z, d.join("package.zip")).unwrap();
            }
        };
        let now = || state.lib.lock().unwrap().forks[0].clone();
        let read = |p: &str| fs::read_to_string(dir.join(p)).unwrap();

        seed();
        println!("{}", update(app.handle(), &state, &now(), Some(&AsNew { name: "Vodka Two".into(), carry_cache: false })).unwrap());
        let two = state.lib.lock().unwrap().forks[1].clone();
        let tag = two.source.as_ref().unwrap().branch.clone();
        assert!(two.version.as_deref().unwrap().starts_with(&format!("{repo} {tag} ")) && two.name == "Vodka Two");
        assert_eq!((read("vodka.exe").as_str(), read("BUILD.txt").as_str()), ("old", label), "the old build is untouched");

        seed();
        println!("{}", update(app.handle(), &state, &now(), None).unwrap());
        let f = now();
        assert_eq!(f.name, format!("Vodka {}", tag.trim_start_matches('v')));
        assert!(f.version.unwrap().starts_with(&format!("{repo} {tag} ")) && read("BUILD.txt").contains(&tag) && !read("BUILD.txt").contains("v0.0.1"));
        assert!(fs::metadata(dir.join("vodka.exe")).unwrap().len() > 1_000_000 && dir.join("shader-replace").is_dir());
        assert_eq!((read("bindings.ini").as_str(), read("mods/my.dll").as_str(), read("data/7952987A/saves/s1").as_str()), ("mine", "mine", "save"));
        let b = crate::saves::backups(&state.data_dir);
        assert!(b.len() == 1 && b[0].reason.contains(&tag) && Path::new(&b[0].path).join("saves/s1").is_file());

        println!("{}", rollback(&state, "v").unwrap());
        let f = now();
        assert_eq!((f.name.as_str(), read("vodka.exe").as_str(), read("BUILD.txt").as_str()), ("Vodka 0.0.1", "old", label));
        let left = fs::read_dir(dir.join("shader-replace")).map(|d| d.flatten().filter(|e| e.path().is_file()).count()).unwrap_or(0);
        assert_eq!(left, 0, "no new shader is left among the old files");
        assert_eq!(read("mods/my.dll"), "mine");
        let _ = fs::remove_dir_all(&root);
    }
}
