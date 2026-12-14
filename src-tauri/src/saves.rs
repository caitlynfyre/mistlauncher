//! Save checker and sync.
//!
//! A fork's save is `<data>\7952987A\saves` (+ `storage`): versioned containers whose version numbers
//! differ between forks, so a transfer always replaces the whole tree, never mixes files. Forks that
//! share a data folder (Gimzzy 1.x and 2.0) count as one save location.
//!
//! Auto sync, before each launch: if another location holds a newer save, this fork's is backed up
//! and the newer one copied in. If this fork's own save also changed since it was last in sync, the
//! two moved apart: the launcher asks instead of overwriting. Every overwrite keeps a backup first.

use crate::store::{self, Fork, Library};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub key: String,
    /// The title folder (…\7952987A) holding saves\ and storage\.
    pub dir: String,
    pub fork_ids: Vec<String>,
    pub newest: Option<i64>,
    pub files: u32,
    pub bytes: u64,
    pub problems: Vec<String>,
    /// All its forks keep their save out of sync.
    pub separate: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub id: String,
    pub path: String,
    pub location_dir: String,
    pub fork_names: Vec<String>,
    pub newest: Option<i64>,
    pub created: i64,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub fork_id: String,
    pub mine: Option<i64>,
    pub newest: Option<i64>,
    pub newest_forks: Vec<String>,
}

fn key_of(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string()
}

/// The folder holding saves\ under a fork's data folder: 7952987A, or the first child that has saves\.
/// A build that was never started has neither: 7952987A is where the game will look, so a save can be put there.
pub fn title_dir(data_dir: &str) -> Option<PathBuf> {
    let d = PathBuf::from(data_dir);
    let known = d.join("7952987A");
    if known.join("saves").is_dir() || known.is_dir() {
        return Some(known);
    }
    let other = fs::read_dir(&d).ok().and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.join("saves").is_dir()));
    Some(other.unwrap_or(known))
}

fn mtime(m: &fs::Metadata) -> Option<i64> {
    m.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs() as i64)
}

/// Newest file time, file count, bytes and problems of a saves tree.
fn scan(dir: &Path) -> (Option<i64>, u32, u64, Vec<String>) {
    let mut newest = None;
    let mut files = 0;
    let mut bytes = 0;
    let mut problems = vec![];
    let mut stack = vec![dir.join("saves"), dir.join("storage")];
    let own_settings = dir.join("storage").join(SETTINGS);
    while let Some(d) = stack.pop() {
        // The game's settings are each fork's own: changing them doesn't make a newer save.
        if d == own_settings {
            continue;
        }
        let Ok(rd) = fs::read_dir(&d) else { continue };
        let mut names = vec![];
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if m.is_dir() {
                stack.push(e.path());
            } else {
                files += 1;
                bytes += m.len();
                newest = newest.max(mtime(&m));
                if name == "0" && m.len() == 0 {
                    problems.push(format!("empty save data in {}", e.path().strip_prefix(dir).unwrap_or(&e.path()).display()));
                }
                names.push(name);
            }
        }
        // A save version folder (v123) holds its data (0) and its manifest.
        let is_version = d.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('v') && n[1..].chars().all(|c| c.is_ascii_digit()) && n.len() > 1);
        if is_version && d.starts_with(dir.join("saves")) {
            for need in ["manifest", "0"] {
                if !names.iter().any(|n| n == need) {
                    problems.push(format!("{} has no {need}", d.strip_prefix(dir).unwrap_or(&d).display()));
                }
            }
        }
    }
    (newest, files, bytes, problems)
}

pub fn locations(lib: &Library) -> Vec<Location> {
    let mut map: HashMap<String, Location> = HashMap::new();
    let mut order = vec![];
    for f in &lib.forks {
        let Some(t) = f.data_dir.as_deref().and_then(title_dir) else { continue };
        let k = key_of(&t);
        let loc = map.entry(k.clone()).or_insert_with(|| {
            order.push(k.clone());
            let (newest, files, bytes, problems) = scan(&t);
            Location { key: k.clone(), dir: t.to_string_lossy().into_owned(), fork_ids: vec![], newest, files, bytes, problems, separate: true }
        });
        loc.fork_ids.push(f.id.clone());
        loc.separate &= f.save_separate;
    }
    order.into_iter().filter_map(|k| map.remove(&k)).collect()
}

// ---- sync record: the newest file time each location had when it was last in sync ----

fn record_path(data: &Path) -> PathBuf {
    data.join("sync.json")
}
fn load_record(data: &Path) -> HashMap<String, i64> {
    fs::read_to_string(record_path(data)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn save_record(data: &Path, r: &HashMap<String, i64>) {
    if let Ok(j) = serde_json::to_vec_pretty(r) {
        let _ = store::write_atomic(&record_path(data), &j, false);
    }
}

// ---- copying ----

/// storage\settings (settings.xml: the game's graphics, video and FPS settings) stays with each fork:
/// a sync carries the playthrough across, never one fork's settings into another.
const SETTINGS: &str = "settings";

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            // CopyFileEx keeps the file times, so a copied save keeps its age.
            fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}

/// copy_tree that counts the files it copied.
pub(crate) fn copy_tree_count(src: &Path, dst: &Path) -> std::io::Result<u64> {
    fs::create_dir_all(dst)?;
    let mut n = 0;
    for e in fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            n += copy_tree_count(&e.path(), &to)?;
        } else {
            fs::copy(e.path(), &to)?;
            n += 1;
        }
    }
    Ok(n)
}

fn backups_root(data: &Path) -> PathBuf {
    data.join("save-backups")
}

fn names_of(lib: &Library, loc: &Location) -> Vec<String> {
    loc.fork_ids.iter().filter_map(|id| lib.forks.iter().find(|f| &f.id == id)).map(|f| f.name.clone()).collect()
}

/// Copies a location's saves\ and storage\ into a new backup folder.
fn backup(data: &Path, lib: &Library, loc: &Location, reason: &str) -> Result<Option<String>, String> {
    let src = PathBuf::from(&loc.dir);
    if !src.join("saves").is_dir() {
        return Ok(None);
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let slug = crate::detect::slug(&loc.dir.replace('\\', " "));
    let slug: String = slug.chars().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
    let id = format!("{stamp}-{}", crate::detect::slug(reason));
    let dst = backups_root(data).join(slug.trim_matches('-')).join(&id);
    for sub in ["saves", "storage"] {
        if src.join(sub).is_dir() {
            copy_tree(&src.join(sub), &dst.join(sub)).map_err(|e| format!("backing up the save: {e}"))?;
        }
    }
    let meta = Backup {
        id: format!("{}/{}", slug.trim_matches('-'), id),
        path: dst.to_string_lossy().into_owned(),
        location_dir: loc.dir.clone(),
        fork_names: names_of(lib, loc),
        newest: loc.newest,
        created: chrono::Utc::now().timestamp(),
        reason: reason.into(),
    };
    let _ = fs::write(dst.join("backup.json"), serde_json::to_vec_pretty(&meta).unwrap_or_default());
    prune(&dst.parent().unwrap().to_path_buf(), lib.settings.backups_keep.max(1) as usize);
    Ok(Some(meta.path))
}

/// A backup of the build's save before an update. False when it has none yet.
pub fn before_update(data: &Path, lib: &Library, fork: &Fork, version: &str) -> Result<bool, String> {
    let Some(loc) = locations(lib).into_iter().find(|l| l.fork_ids.contains(&fork.id)) else { return Ok(false) };
    Ok(backup(data, lib, &loc, &format!("before the update to {version}"))?.is_some())
}

fn prune(dir: &Path, keep: usize) {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    all.sort();
    while all.len() > keep {
        let _ = fs::remove_dir_all(all.remove(0));
    }
}

pub fn backups(data: &Path) -> Vec<Backup> {
    let mut v = vec![];
    for loc in fs::read_dir(backups_root(data)).into_iter().flatten().flatten() {
        for b in fs::read_dir(loc.path()).into_iter().flatten().flatten() {
            if let Some(m) = fs::read_to_string(b.path().join("backup.json")).ok().and_then(|t| serde_json::from_str::<Backup>(&t).ok()) {
                v.push(m);
            }
        }
    }
    v.sort_by(|a, b| b.created.cmp(&a.created));
    v
}

/// Replaces `to`'s saves\ and storage\ with `from_dir`'s, backing `to` up first.
fn replace(data: &Path, lib: &Library, from_dir: &Path, to: &Location, reason: &str) -> Result<Option<String>, String> {
    let to_dir = PathBuf::from(&to.dir);
    if !from_dir.join("saves").is_dir() {
        return Err(format!("no saves in {}", from_dir.display()));
    }
    let backup = backup(data, lib, to, reason)?;
    for sub in ["saves", "storage"] {
        let src = from_dir.join(sub);
        if !src.is_dir() {
            continue;
        }
        let dst = to_dir.join(sub);
        let incoming = to_dir.join(format!("{sub}.syncing"));
        let old = to_dir.join(format!("{sub}.old"));
        let _ = fs::remove_dir_all(&incoming);
        let _ = fs::remove_dir_all(&old);
        copy_tree(&src, &incoming).map_err(|e| format!("copying the save: {e}"))?;
        if sub == "storage" {
            // Keep the receiving fork's own settings (or none, so the game writes its defaults).
            let _ = fs::remove_dir_all(incoming.join(SETTINGS));
            if dst.join(SETTINGS).is_dir() {
                copy_tree(&dst.join(SETTINGS), &incoming.join(SETTINGS)).map_err(|e| format!("keeping the build's settings: {e}"))?;
            }
        }
        if dst.exists() {
            fs::rename(&dst, &old).map_err(|e| format!("moving the old save aside: {e}"))?;
        }
        if let Err(e) = fs::rename(&incoming, &dst) {
            let _ = fs::rename(&old, &dst);
            return Err(format!("putting the new save in place: {e}"));
        }
        let _ = fs::remove_dir_all(&old);
    }
    Ok(backup)
}

pub enum SyncOutcome {
    Nothing,
    Copied { from: Vec<String>, newest: Option<i64> },
    Conflict(Conflict),
}

/// Before a launch. `choice`: None (ask on conflict), Some("take") or Some("keep").
pub fn before_launch(data: &Path, lib: &Library, fork: &Fork, choice: Option<&str>) -> Result<SyncOutcome, String> {
    if !lib.settings.auto_sync || fork.save_separate || choice == Some("keep") {
        return Ok(SyncOutcome::Nothing);
    }
    let locs = locations(lib);
    let Some(mine) = locs.iter().find(|l| l.fork_ids.contains(&fork.id)) else { return Ok(SyncOutcome::Nothing) };
    let Some(best) = locs.iter().filter(|l| l.key != mine.key && !l.separate && l.newest.is_some()).max_by_key(|l| l.newest) else {
        return Ok(SyncOutcome::Nothing);
    };
    if best.newest <= mine.newest {
        return Ok(SyncOutcome::Nothing);
    }
    let mut rec = load_record(data);
    let moved_on = match (rec.get(&mine.key), mine.newest) {
        (Some(&synced), Some(now)) => now > synced,
        _ => false,
    };
    if moved_on && choice != Some("take") {
        return Ok(SyncOutcome::Conflict(Conflict { fork_id: fork.id.clone(), mine: mine.newest, newest: best.newest, newest_forks: names_of(lib, best) }));
    }
    replace(data, lib, Path::new(&best.dir), mine, "before-sync")?;
    if let Some(n) = best.newest {
        rec.insert(mine.key.clone(), n);
        rec.insert(best.key.clone(), n);
    }
    save_record(data, &rec);
    Ok(SyncOutcome::Copied { from: names_of(lib, best), newest: best.newest })
}

/// By hand: copy one fork's save to another fork.
pub fn transfer(data: &Path, lib: &Library, from: &str, to: &str) -> Result<(), String> {
    let locs = locations(lib);
    let a = locs.iter().find(|l| l.fork_ids.iter().any(|i| i == from)).ok_or("the source build has no save folder")?;
    let b = locs.iter().find(|l| l.fork_ids.iter().any(|i| i == to)).ok_or("the target build has no save folder")?;
    if a.key == b.key {
        return Err("those builds already share one save folder".into());
    }
    replace(data, lib, Path::new(&a.dir), b, "before-transfer")?;
    let mut rec = load_record(data);
    if let Some(n) = a.newest {
        rec.insert(a.key.clone(), n);
        rec.insert(b.key.clone(), n);
    }
    save_record(data, &rec);
    Ok(())
}

pub fn restore(data: &Path, lib: &Library, backup_path: &str) -> Result<(), String> {
    let b = backups(data).into_iter().find(|b| b.path == backup_path).ok_or("no such backup")?;
    let locs = locations(lib);
    let loc = locs.iter().find(|l| l.key == key_of(Path::new(&b.location_dir))).cloned().unwrap_or_else(|| Location {
        key: key_of(Path::new(&b.location_dir)),
        dir: b.location_dir.clone(),
        fork_ids: vec![],
        newest: None,
        files: 0,
        bytes: 0,
        problems: vec![],
        separate: false,
    });
    replace(data, lib, Path::new(&b.path), &loc, "before-restore")?;
    let mut rec = load_record(data);
    let (newest, ..) = scan(Path::new(&loc.dir));
    if let Some(n) = newest {
        rec.insert(loc.key.clone(), n);
    }
    save_record(data, &rec);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Library, Mode, Settings};

    fn fork(id: &str, data: &Path) -> Fork {
        Fork {
            id: id.into(),
            name: id.into(),
            path: data.to_string_lossy().into(),
            family: "larp".into(),
            version: None,
            modes: vec![Mode { id: "series-s".into(), label: "Series S".into(), script: "x".into(), hint: "".into() }],
            default_mode: "series-s".into(),
            log_path: None,
            data_dir: Some(data.to_string_lossy().into()),
            game_dir: None,
            icon: None,
            background: None,
            playtime_secs: 0,
            last_played: None,
            added: 0,
            favorite: false,
            intro: false,
            placeholder: None,
            save_separate: false,
            source: None,
            pinned: false,
        }
    }

    fn write_save(data: &Path, ver: u32, content: &str, age_secs: u64) {
        let v = data.join("7952987A/saves/0009/guid/SARC0015~x").join(format!("v{ver}"));
        let _ = fs::remove_dir_all(data.join("7952987A/saves"));
        fs::create_dir_all(&v).unwrap();
        for (n, c) in [("0", content), ("1", "x"), ("manifest", "m")] {
            let p = v.join(n);
            fs::write(&p, c).unwrap();
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs);
            fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
    }

    #[test]
    fn a_build_never_started_gets_the_save() {
        let root = std::env::temp_dir().join(format!("mist-fresh-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (played, one, two, data) = (root.join("played"), root.join("one/data"), root.join("two/data"), root.join("launcher"));
        write_save(&played, 10, "mine", 60);
        let lib = Library { version: 1, forks: vec![fork("played", &played), fork("one", &one), fork("two", &two)], selected: None, settings: Settings::default() };
        // At the first Play, and right after an install.
        assert!(matches!(before_launch(&data, &lib, &lib.forks[1], None).unwrap(), SyncOutcome::Copied { .. }));
        transfer(&data, &lib, "played", "two").unwrap();
        for d in [&one, &two] {
            assert_eq!(fs::read_to_string(d.join("7952987A/saves/0009/guid/SARC0015~x/v10/0")).unwrap(), "mine");
        }
        assert!(matches!(before_launch(&data, &lib, &lib.forks[1], None).unwrap(), SyncOutcome::Nothing));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sync_copies_newest_then_asks_when_both_moved_on() {
        let root = std::env::temp_dir().join(format!("fl-saves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (a, b, data) = (root.join("a"), root.join("b"), root.join("launcher"));
        write_save(&a, 10, "old", 3600);
        write_save(&b, 99, "new", 60);
        let lib = Library { version: 1, forks: vec![fork("a", &a), fork("b", &b)], selected: None, settings: Settings::default() };

        // a is older: b's save comes in, the whole tree (v99 replaces v10), a backed up first.
        assert!(matches!(before_launch(&data, &lib, &lib.forks[0], None).unwrap(), SyncOutcome::Copied { .. }));
        assert!(a.join("7952987A/saves/0009/guid/SARC0015~x/v99/0").is_file());
        assert!(!a.join("7952987A/saves/0009/guid/SARC0015~x/v10").exists());
        assert_eq!(backups(&data).len(), 1);
        // In sync now: nothing to do either way.
        assert!(matches!(before_launch(&data, &lib, &lib.forks[0], None).unwrap(), SyncOutcome::Nothing));
        assert!(matches!(before_launch(&data, &lib, &lib.forks[1], None).unwrap(), SyncOutcome::Nothing));

        // Both play apart: a then b (b newest). Launching a must ask, not overwrite.
        write_save(&a, 100, "a-played", 30);
        write_save(&b, 101, "b-played", 5);
        assert!(matches!(before_launch(&data, &lib, &lib.forks[0], None).unwrap(), SyncOutcome::Conflict(_)));
        assert!(a.join("7952987A/saves/0009/guid/SARC0015~x/v100").exists(), "untouched while asking");
        assert!(matches!(before_launch(&data, &lib, &lib.forks[0], Some("keep")).unwrap(), SyncOutcome::Nothing));
        assert!(matches!(before_launch(&data, &lib, &lib.forks[0], Some("take")).unwrap(), SyncOutcome::Copied { .. }));
        assert!(a.join("7952987A/saves/0009/guid/SARC0015~x/v101").exists());

        // Restore brings a's own v100 back (from the backup made before "take").
        let bk = backups(&data).into_iter().find(|b| Path::new(&b.path).join("saves/0009/guid/SARC0015~x/v100").exists()).unwrap();
        restore(&data, &lib, &bk.path).unwrap();
        assert!(a.join("7952987A/saves/0009/guid/SARC0015~x/v100").exists());
        assert!(locations(&lib).iter().all(|l| l.problems.is_empty()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_leaves_each_forks_game_settings_alone() {
        let root = std::env::temp_dir().join(format!("fl-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (a, b, c, data) = (root.join("a"), root.join("b"), root.join("c"), root.join("launcher"));
        write_save(&a, 10, "old", 3600);
        write_save(&b, 99, "new", 60);
        write_save(&c, 5, "oldest", 7200);
        let set = |d: &Path, v: &str| {
            let s = d.join("7952987A/storage/settings");
            fs::create_dir_all(&s).unwrap();
            fs::write(s.join("settings.xml"), v).unwrap();
        };
        set(&a, "a-settings");
        set(&b, "b-settings");
        set(&c, "c-settings");
        // b's progress file sits in storage\ beside its settings and must travel with the save.
        let g = b.join("7952987A/storage/GA411_1");
        fs::write(&g, "progress").unwrap();
        fs::File::options().write(true).open(&g).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60)).unwrap();
        // Touching a's settings just now doesn't make a's save the newest.
        let lib = Library { version: 1, forks: vec![fork("a", &a), fork("b", &b), fork("c", &c)], selected: None, settings: Settings::default() };
        assert!(matches!(before_launch(&data, &lib, &lib.forks[0], None).unwrap(), SyncOutcome::Copied { .. }));
        assert!(a.join("7952987A/saves/0009/guid/SARC0015~x/v99/0").is_file());
        assert!(a.join("7952987A/storage/GA411_1").is_file());
        assert_eq!(fs::read_to_string(a.join("7952987A/storage/settings/settings.xml")).unwrap(), "a-settings");
        // A fork with no settings yet gets none, so the game writes its defaults.
        fs::remove_dir_all(c.join("7952987A/storage/settings")).unwrap();
        assert!(matches!(before_launch(&data, &lib, &lib.forks[2], None).unwrap(), SyncOutcome::Copied { .. }));
        assert!(c.join("7952987A/storage/GA411_1").is_file());
        assert!(!c.join("7952987A/storage/settings").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
