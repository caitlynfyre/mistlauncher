//! Runs the GTA VI Rich Presence mod's helper while a game is played.
//!
//! The mod has two halves: `discord_rpc.luau` inside the game, and a helper that passes what the
//! script writes on to Discord. A build that has the script (and has it switched on) gets the
//! helper started with it and closed after it. Nothing is downloaded: the helper is whatever the
//! user put in `data\discord-rpc`, or the mod's own installation.

use crate::procs;
use crate::store::Fork;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const EXE: &str = "gta6_rpc.exe";
const SCRIPT: &str = "gta6_rpc.py";

/// The running helper. Dropping it ends the helper and anything it started, also when the
/// launcher itself goes away. Discord clears the status when the connection closes.
pub struct Helper(isize);

impl Drop for Helper {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0 as HANDLE) };
    }
}

impl Helper {
    /// Gives the helper time to see that the game is gone and clear the status itself.
    pub fn finish(self) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(6));
            drop(self);
        });
    }
}

/// VISE keeps its scripts beside the exe it loads into.
fn wants(fork: &Fork) -> bool {
    let root = Path::new(&fork.path);
    ["scripts", "bin/scripts", "target/release/scripts"].iter().any(|s| root.join(s).join("discord_rpc.luau").is_file())
}

/// A real pythonw.exe. The one in WindowsApps only opens the Store.
fn pythonw(path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|d| d.is_absolute() && !d.to_string_lossy().to_lowercase().contains("windowsapps"))
        .map(|d| d.join("pythonw.exe"))
        .find(|p| p.is_file())
}

fn find(dirs: &[PathBuf], python: Option<PathBuf>) -> Option<(PathBuf, Option<PathBuf>)> {
    dirs.iter().find_map(|d| {
        let (exe, py) = (d.join(EXE), d.join(SCRIPT));
        if exe.is_file() {
            return Some((exe, None));
        }
        if py.is_file() {
            return python.clone().map(|p| (p, Some(py)));
        }
        None
    })
}

fn spawn(program: &Path, script: Option<&Path>) -> Result<Helper, String> {
    let mut c = Command::new(program);
    if let Some(s) = script {
        c.arg("-I").arg(s);
    }
    c.current_dir(script.unwrap_or(program).parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err("no job object".into());
    }
    let helper = Helper(job as isize);
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let set = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if set == 0 {
        return Err("the job can't be set to close with the launcher".into());
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if unsafe { AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) } == 0 {
        let _ = child.kill();
        return Err("the helper can't be grouped".into());
    }
    Ok(helper)
}

/// Starts the helper for a build that uses it. None: not wanted, or it already runs (the mod's own
/// installer starts it with Windows). Err: wanted, but it can't run; the game doesn't need it.
pub fn start(data: &Path, fork: &Fork) -> Result<Option<Helper>, String> {
    if !wants(fork) || procs::all().iter().any(|(_, n)| n.eq_ignore_ascii_case(EXE)) {
        return Ok(None);
    }
    let mut dirs = vec![data.join("discord-rpc")];
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join("GTA6-Discord-RPC"));
    }
    let python = std::env::var_os("PATH").and_then(|p| pythonw(&p));
    match find(&dirs, python) {
        Some((program, script)) => spawn(&program, script.as_deref()).map(Some),
        None if dirs.iter().any(|d| d.join(SCRIPT).is_file()) => Err("its helper needs Python, which isn't installed".into()),
        None => Err(format!("its helper isn't in {}", dirs[0].display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alive(job: &Helper) -> usize {
        procs::in_job(job.0).unwrap().len()
    }

    #[test]
    fn finds_the_helper() {
        let root = std::env::temp_dir().join(format!("mist-drp-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let dirs = [a.clone(), b.clone()];
        let py = Some(PathBuf::from(r"C:\Python\pythonw.exe"));
        assert!(find(&dirs, py.clone()).is_none());
        std::fs::write(b.join(EXE), "").unwrap();
        assert_eq!(find(&dirs, None), Some((b.join(EXE), None)));
        // The launcher's own folder goes first; without Python its script is skipped.
        std::fs::write(a.join(SCRIPT), "").unwrap();
        assert_eq!(find(&dirs, py.clone()), Some((py.unwrap(), Some(a.join(SCRIPT)))));
        assert_eq!(find(&dirs, None), Some((b.join(EXE), None)));

        let apps = root.join("WindowsApps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("pythonw.exe"), "").unwrap();
        std::fs::write(a.join("pythonw.exe"), "").unwrap();
        let path = std::env::join_paths([&apps, &a]).unwrap();
        assert_eq!(pythonw(&path), Some(a.join("pythonw.exe")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn helper_ends_when_dropped() {
        let ping = Path::new(r"C:\Windows\System32\ping.exe");
        // A stand-in that would run for a minute; cmd starts it as a child, like the packed exe does.
        let dir = std::env::temp_dir().join(format!("mist-drp-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bat = dir.join("helper.cmd");
        std::fs::write(&bat, format!("@\"{}\" -n 60 127.0.0.1 >nul\r\n", ping.display())).unwrap();
        let h = spawn(&bat, None).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        assert!(alive(&h) >= 2, "shell and its child");
        let ids = procs::in_job(h.0).unwrap();
        drop(h);
        std::thread::sleep(Duration::from_millis(700));
        assert!(!procs::all().iter().any(|(p, _)| ids.contains(p)), "all ended");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
