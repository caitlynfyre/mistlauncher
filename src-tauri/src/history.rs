//! Keeps playtime honest against the forks' own logs.
//!
//! Every larp/gimzzy/darner run writes a log with timestamps from start to finish. A run the
//! launcher missed (it was closed mid-game, the game was started from its .cmd, or it was played
//! before the build was added) is added as a recovered session; a session that ran on long after its log ended (the launcher waited on
//! something the game had opened) is cut back to when the game stopped writing.

use crate::perf;
use crate::store::{self, Library, Session};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A log shorter than this is a start that never got anywhere.
const MIN_RUN: i64 = 60;
/// A session may end this long after its log before it's cut back (closing the game, the .cmd).
const SLACK: i64 = 300;
/// A log written to this recently may belong to a game that is still running.
const LIVE: i64 = 120;

#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub added: Vec<(String, i64)>,
    pub trimmed: Vec<(String, i64)>,
}

/// Works out the changes. `busy`: the fork running now, whose log is still being written.
pub fn plan(sessions: &mut Vec<Session>, runs: &[perf::Run], busy: Option<&str>, now: i64) -> Changes {
    let mut ch = Changes::default();
    for r in runs {
        let Some(fid) = r.fork_id.as_deref() else { continue };
        if r.end - r.start < MIN_RUN || r.end > now - LIVE {
            continue;
        }
        if busy == Some(fid) && r.end > now - 600 {
            continue;
        }
        let overlapping: Vec<usize> = sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| s.fork_id == fid && s.start <= r.end + 60 && s.end >= r.start - 60)
            .map(|(i, _)| i)
            .collect();
        if overlapping.is_empty() {
            sessions.push(Session {
                fork_id: fid.to_string(),
                mode: r.console.clone().unwrap_or_default(),
                start: r.start,
                end: r.end,
                exit_code: None,
                stopped: false,
                log_copy: Some(r.file.clone()),
                recovered: true,
            });
            ch.added.push((fid.to_string(), r.end - r.start));
        } else if let [i] = overlapping[..] {
            let s = &mut sessions[i];
            if !s.stopped && !s.recovered && s.end > r.end + SLACK && s.start <= r.start + SLACK {
                let cut = s.end - r.end;
                s.end = r.end;
                ch.trimmed.push((fid.to_string(), cut));
            }
        }
    }
    sessions.sort_by_key(|s| s.start);
    ch
}

/// Reads the logs and applies the changes to the sessions and the library's playtimes.
/// Returns true if anything changed.
pub fn reconcile(data: &Path, lib_m: &std::sync::Mutex<Library>, busy: Option<&str>) -> bool {
    let lib = lib_m.lock().unwrap().clone();
    let runs = perf::runs(data, &lib);
    let _guard = store::SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let mut sessions = store::load_sessions(data);
    let ch = plan(&mut sessions, &runs, busy, chrono::Utc::now().timestamp());
    if ch != Changes::default() && store::save_sessions(data, &sessions).is_err() {
        return false;
    }
    let mut lib = lib_m.lock().unwrap();
    let changed = totals(&mut lib, &sessions);
    if changed {
        let _ = store::save(data, &lib);
    }
    changed || ch != Changes::default()
}

/// What an import brought in, for the message the player sees.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub sessions: usize,
    pub builds: usize,
    /// Played there, but not in this library.
    pub missing: Vec<String>,
}

/// The data folder in or under the folder the player picked.
fn find_data(picked: &Path) -> Option<PathBuf> {
    ["", "data", "app/data", "MistLauncher/data"].iter().map(|s| picked.join(s)).find(|d| d.join("library.json").is_file())
}

fn same_path(a: &str, b: &str) -> bool {
    let norm = |p: &str| p.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// Takes over the sessions of another copy of the launcher. Builds are matched by folder, since the
/// same build can have another id there. Its sessions replace those read from logs for the same
/// time; what this launcher recorded itself stays.
pub fn import(data: &Path, lib: &Library, picked: &Path) -> Result<Imported, String> {
    let from = find_data(picked).ok_or("No launcher data there. Choose the folder of the other launcher, or its data folder")?;
    if let (Ok(a), Ok(b)) = (from.canonicalize(), data.canonicalize()) {
        if a == b {
            return Err("That is this launcher's own folder".into());
        }
    }
    let text = std::fs::read_to_string(from.join("library.json")).map_err(|e| e.to_string())?;
    let other: Library = serde_json::from_str(&text).map_err(|e| format!("its library can't be read: {e}"))?;
    let ids: HashMap<&str, &str> = other
        .forks
        .iter()
        .filter_map(|o| Some((o.id.as_str(), lib.forks.iter().find(|f| same_path(&f.path, &o.path))?.id.as_str())))
        .collect();

    let _guard = store::SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let mut sessions = store::load_sessions(data);
    let (mut out, mut builds) = (Imported::default(), HashSet::new());
    for mut s in store::load_sessions(&from) {
        let Some(id) = ids.get(s.fork_id.as_str()) else {
            let name = other.forks.iter().find(|f| f.id == s.fork_id).map_or(&s.fork_id, |f| &f.name);
            if !out.missing.contains(name) {
                out.missing.push(name.clone());
            }
            continue;
        };
        s.fork_id = id.to_string();
        let clash = |x: &Session| x.fork_id == s.fork_id && x.start < s.end && x.end > s.start;
        if s.end <= s.start || sessions.iter().any(|x| clash(x) && (!x.recovered || s.recovered)) {
            continue;
        }
        sessions.retain(|x| !clash(x));
        builds.insert(s.fork_id.clone());
        sessions.push(s);
        out.sessions += 1;
    }
    out.builds = builds.len();
    if out.sessions > 0 {
        let file = data.join("sessions.jsonl");
        if file.exists() {
            std::fs::copy(&file, data.join("sessions.jsonl.bak")).map_err(|e| format!("backing up the sessions: {e}"))?;
        }
        sessions.sort_by_key(|s| s.start);
        store::save_sessions(data, &sessions)?;
    }
    Ok(out)
}

/// Playtime is the sum of the fork's sessions: the session file is only ever appended to, so it's
/// the record that survives (a total kept on its own can be lost to a crash or an overwrite).
/// A fork with no sessions keeps what it has. Returns true if any total changed.
pub fn totals(lib: &mut Library, sessions: &[Session]) -> bool {
    let mut changed = false;
    for f in lib.forks.iter_mut() {
        let mine: Vec<&Session> = sessions.iter().filter(|s| s.fork_id == f.id).collect();
        if mine.is_empty() {
            continue;
        }
        let sum: u64 = mine.iter().map(|s| (s.end - s.start).max(0) as u64).sum();
        let last = mine.iter().map(|s| s.end).max();
        if f.playtime_secs != sum {
            f.playtime_secs = sum;
            changed = true;
        }
        if last > f.last_played {
            f.last_played = last;
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(fork: &str, start: i64, end: i64) -> perf::Run {
        let mut r: perf::Run = serde_json::from_value(serde_json::json!({
            "file": format!("{fork}-{start}.log"), "forkId": fork, "console": "Series S", "start": start, "end": end,
            "playSecs": 0.0, "loadSecs": null, "frames": 0, "avgFps": 0.0, "medianFps": 0.0, "lowFps": 0.0,
            "worstMs": 0.0, "hitches": 0, "points": [], "mentions": []
        }))
        .unwrap();
        r.fork_id = Some(fork.into());
        r
    }
    fn sess(fork: &str, start: i64, end: i64) -> Session {
        Session { fork_id: fork.into(), mode: "Series S".into(), start, end, exit_code: Some(0), stopped: false, log_copy: None, recovered: false }
    }

    #[test]
    fn adds_missed_trims_long_keeps_good() {
        let mut s = vec![sess("a", 1000, 5000), sess("b", 10_000, 20_000), sess("a", 30_000, 31_000)];
        let runs = vec![
            run("a", 1005, 4990),       // matches: untouched
            run("b", 10_010, 15_000),   // session ran 5000 s past the log: cut
            run("a", 22_000, 25_000),   // nobody saw it: added
            run("a", 500, 520),         // too short
            run("c", 100, 900),         // played before the launcher knew the build: added
            run("a", 40_000, 49_700),   // the running fork's
            run("c", 40_000, 49_990),   // still being written
        ];
        let ch = plan(&mut s, &runs, Some("a"), 50_000);
        assert_eq!(ch.added, vec![("a".to_string(), 3000), ("c".to_string(), 800)]);
        assert_eq!(ch.trimmed, vec![("b".to_string(), 5000)]);
        assert_eq!(s.len(), 5);
        assert!(s.iter().any(|x| x.recovered && x.start == 22_000));
        assert_eq!(s.iter().find(|x| x.fork_id == "b").unwrap().end, 15_000);
        // Running it again changes nothing.
        assert_eq!(plan(&mut s, &runs, Some("a"), 50_000), Changes::default());
    }

    #[test]
    fn a_new_library_gets_its_history() {
        let mut s = vec![];
        let ch = plan(&mut s, &[run("a", 1000, 5000), run("b", 7000, 8000)], None, 50_000);
        assert_eq!(ch.added.len(), 2);
        assert!(s.iter().all(|x| x.recovered));
    }

    #[test]
    fn imports_another_launchers_sessions() {
        let root = std::env::temp_dir().join(format!("mist-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (mine, other) = (root.join("mine"), root.join("other"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::create_dir_all(other.join("app/data")).unwrap();
        let lib = |forks: &[(&str, &str)]| -> Library {
            let forks: Vec<_> = forks
                .iter()
                .map(|(id, path)| serde_json::json!({ "id": id, "name": id, "path": path, "family": "larp", "modes": [], "defaultMode": "" }))
                .collect();
            serde_json::from_value(serde_json::json!({ "forks": forks })).unwrap()
        };
        let here = lib(&[("new-id", "C:\\Builds\\One")]);
        assert!(import(&mine, &here, &other.join("nothing")).is_err());
        store::save(&other.join("app/data"), &lib(&[("old-id", "c:/builds/one/"), ("gone", "C:\\Builds\\Two")])).unwrap();
        store::save_sessions(&other.join("app/data"), &[sess("old-id", 1000, 5000), sess("old-id", 10_000, 11_000), sess("gone", 1, 900)]).unwrap();
        // Here: the first run known from its log, the second recorded by this launcher.
        let mut from_log = sess("new-id", 1010, 4000);
        from_log.recovered = true;
        store::save_sessions(&mine, &[from_log, sess("new-id", 10_000, 11_000)]).unwrap();

        let got = import(&mine, &here, &other).unwrap();
        assert_eq!(got, Imported { sessions: 1, builds: 1, missing: vec!["gone".into()] });
        let s = store::load_sessions(&mine);
        assert_eq!(s.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(), vec![(1000, 5000), (10_000, 11_000)]);
        assert_eq!(import(&mine, &here, &other).unwrap().sessions, 0, "a second import adds nothing");
        assert!(import(&other.join("app/data"), &here, &other).is_err(), "its own folder");
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod real {
    /// RECON_DATA=<copy of a data folder> [IMPORT_FROM=<another launcher's folder>] cargo test real_reconcile -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_reconcile() {
        let data = std::path::PathBuf::from(std::env::var("RECON_DATA").expect("RECON_DATA"));
        let lib = crate::store::load(&data);
        let before: Vec<(String, u64)> = lib.forks.iter().map(|f| (f.id.clone(), f.playtime_secs)).collect();
        let runs = crate::perf::runs(&data, &lib);
        let mut s = crate::store::load_sessions(&data);
        let ch = super::plan(&mut s, &runs, None, chrono::Utc::now().timestamp());
        println!("{ch:?}");
        let m = std::sync::Mutex::new(lib);
        super::reconcile(&data, &m, None);
        if let Ok(from) = std::env::var("IMPORT_FROM") {
            for f in &m.lock().unwrap().forks {
                println!("{:24} {:>6.2} h from logs", f.id, f.playtime_secs as f64 / 3600.0);
            }
            let l = m.lock().unwrap().clone();
            println!("{:?}", super::import(&data, &l, std::path::Path::new(&from)));
            super::reconcile(&data, &m, None);
        }
        // What the console shows before a first start.
        let l = m.lock().unwrap().clone();
        for f in &l.forks {
            let lines = crate::runner::last_log(&data, &l, &f.id);
            println!("{:24} {} console lines, {}", f.id, lines.len(), lines.first().map_or("", |x| &x.text));
        }
        for f in &m.lock().unwrap().forks {
            let b = before.iter().find(|(i, _)| *i == f.id).map(|(_, s)| *s).unwrap_or(0);
            println!("{:24} {:>6.2} h -> {:>6.2} h", f.id, b as f64 / 3600.0, f.playtime_secs as f64 / 3600.0);
        }
    }
}
