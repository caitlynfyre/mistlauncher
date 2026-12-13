//! Which processes belong to a fork's game.
//!
//! A run is the launch script plus whatever runs from the fork's own folder (larp.exe, darner.exe).
//! Other programs the game happens to open (Discord, a browser page on exit) land in the run's job
//! too, but they are not the game: they neither keep a run alive nor get killed by Stop.

use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{JobObjectBasicProcessIdList, QueryInformationJobObject};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, TerminateProcess,
    WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

// Not conhost: one sits beside any console program, the game's or not.
const SHELLS: [&str; 3] = ["cmd.exe", "powershell.exe", "pwsh.exe"];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The full path of a process's exe, when Windows lets us read it.
pub fn image(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
    }
}

/// Every process: (pid, exe file name).
pub fn all() -> Vec<(u32, String)> {
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// The processes in a job, or None if the job can't be read.
pub fn in_job(job: isize) -> Option<Vec<u32>> {
    // Header (two u32) then the ids, pointer-sized.
    let mut buf = vec![0usize; 2 + 1024];
    let ok = unsafe {
        QueryInformationJobObject(
            job as HANDLE,
            JobObjectBasicProcessIdList,
            buf.as_mut_ptr() as *mut _,
            (buf.len() * std::mem::size_of::<usize>()) as u32,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    // On 64-bit the two u32 counts share the first usize.
    let count = (buf[0] >> 32) as usize;
    Some(buf[1..1 + count.min(1024)].iter().map(|&p| p as u32).collect())
}

pub fn under(p: &Path, dir: &Path) -> bool {
    let p = p.to_string_lossy().to_lowercase().replace('/', "\\");
    let mut d = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    if !d.ends_with('\\') {
        d.push('\\');
    }
    p.starts_with(&d)
}

/// Processes running an exe from inside `dir`: the game itself, wherever it was started from.
pub fn from_dir(dir: &Path) -> Vec<(u32, PathBuf)> {
    let me = std::process::id();
    all()
        .into_iter()
        .filter(|(pid, name)| *pid != me && *pid > 4 && name.to_ascii_lowercase().ends_with(".exe"))
        .filter_map(|(pid, _)| image(pid).filter(|p| under(p, dir)).map(|p| (pid, p)))
        .collect()
}

/// The run's own processes: the job's shells and fork-folder exes, plus any fork-folder exe outside
/// the job. None when the job can't be read (then the caller falls back to the job's count).
pub fn of_run(job: isize, dir: &Path) -> Option<Vec<u32>> {
    let ids = if job != 0 { in_job(job)? } else { vec![] };
    let names: std::collections::HashMap<u32, String> = all().into_iter().collect();
    let mut out: Vec<u32> = ids
        .into_iter()
        .filter(|pid| {
            let shell = names.get(pid).is_some_and(|n| SHELLS.contains(&n.to_ascii_lowercase().as_str()));
            shell || image(*pid).is_some_and(|p| under(&p, dir))
        })
        .collect();
    for (pid, _) in from_dir(dir) {
        if !out.contains(&pid) {
            out.push(pid);
        }
    }
    Some(out)
}

pub fn kill(pids: &[u32]) {
    for &pid in pids {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                TerminateProcess(h, 1);
                CloseHandle(h);
            }
        }
    }
}

/// Waits until a process is gone (or `ms` passed).
pub fn wait_for_exit(pid: u32, ms: u32) {
    unsafe {
        // SYNCHRONIZE
        let h = OpenProcess(0x0010_0000, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, ms);
            CloseHandle(h);
        }
    }
}

/// One launcher at a time. Returns false when another is already running: it has been asked to
/// show its window, and this one should quit.
pub fn single_instance(on_show: impl Fn() + Send + 'static) -> bool {
    if std::env::var_os("MIST_MULTI").is_some() {
        return true;
    }
    let mutex = wide("Local\\MistLauncher.single");
    let event = wide("Local\\MistLauncher.show");
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
        if !m.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            // EVENT_MODIFY_STATE
            let e = OpenEventW(0x0002, 0, event.as_ptr());
            if !e.is_null() {
                SetEvent(e);
                CloseHandle(e);
            }
            CloseHandle(m);
            return false;
        }
        // The mutex handle stays open for the life of the process.
        let e = CreateEventW(std::ptr::null(), 0, 0, event.as_ptr()) as isize;
        if e != 0 {
            std::thread::spawn(move || loop {
                if WaitForSingleObject(e as HANDLE, INFINITE) != 0 {
                    break;
                }
                on_show();
            });
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_dir() {
        assert!(under(Path::new(r"D:\Games\Larp-3.0\bin\larp.exe"), Path::new(r"D:\Games\Larp-3.0")));
        assert!(!under(Path::new(r"D:\Games\Larp-3.0b\bin\larp.exe"), Path::new(r"D:\Games\Larp-3.0")));
        assert!(under(Path::new(r"d:\games\darner\target\release\darner.exe"), Path::new("D:/Games/Darner/")));
    }

    #[test]
    fn sees_itself() {
        let me = std::process::id();
        assert!(all().iter().any(|(p, _)| *p == me));
        let exe = image(me).unwrap();
        let dir = exe.parent().unwrap();
        // from_dir leaves the launcher itself out.
        assert!(!from_dir(dir).iter().any(|(p, _)| *p == me));
    }
}
