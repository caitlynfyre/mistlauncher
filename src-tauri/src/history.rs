//! Keeps playtime honest against the forks' own logs.
//!
//! Every larp/gimzzy/darner run writes a log with timestamps from start to finish. A run the
//! launcher missed (it was closed mid-game, or the game was started from its .cmd) is added as a
//! recovered session; a session that ran on long after its log ended (the launcher waited on
//! something the game had opened) is cut back to when the game stopped writing.

use crate::perf;
use crate::store::{self, Library, Session};
use std::path::Path;

/// A log shorter than this is a start that never got anywhere.
const MIN_RUN: i64 = 60;
/// A session may end this long after its log before it's cut back (closing the game, the .cmd).
const SLACK: i64 = 300;

#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub added: Vec<(String, i64)>,
    pub trimmed: Vec<(String, i64)>,
}

/// Works out the changes. `busy`: the fork running now, whose log is still being written.
pub fn plan(sessions: &mut Vec<Session>, runs: &[perf::Run], busy: Option<&str>, now: i64) -> Changes {
    let mut ch = Changes::default();
    // Only from when the launcher began keeping sessions: older logs were before its time.
    let Some(first) = sessions.iter().map(|s| s.start).min() else { return ch };
    for r in runs {
        let Some(fid) = r.fork_id.as_deref() else { continue };
        if r.end - r.start < MIN_RUN || r.start < first - 60 {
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
            run("c", 100, 900),         // before the first session
            run("a", 40_000, 49_990),   // still being written by the running fork
        ];
        let ch = plan(&mut s, &runs, Some("a"), 50_000);
        assert_eq!(ch.added, vec![("a".to_string(), 3000)]);
        assert_eq!(ch.trimmed, vec![("b".to_string(), 5000)]);
        assert_eq!(s.len(), 4);
        assert!(s.iter().any(|x| x.recovered && x.start == 22_000));
        assert_eq!(s.iter().find(|x| x.fork_id == "b").unwrap().end, 15_000);
        // Running it again changes nothing.
        assert_eq!(plan(&mut s, &runs, Some("a"), 50_000), Changes::default());
    }
}

#[cfg(test)]
mod real {
    /// RECON_DATA=<copy of app\data> cargo test real_reconcile -- --ignored --nocapture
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
        for f in &m.lock().unwrap().forks {
            let b = before.iter().find(|(i, _)| *i == f.id).map(|(_, s)| *s).unwrap_or(0);
            println!("{:24} {:>6.2} h -> {:>6.2} h", f.id, b as f64 / 3600.0, f.playtime_secs as f64 / 3600.0);
        }
    }
}
