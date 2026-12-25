// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod art;
mod autobuild;
mod cli;
mod detect;
mod discord;
mod history;
mod hw;
mod ini;
mod knowledge;
mod mods;
mod net;
mod perf;
mod procs;
mod runner;
mod runtimes;
mod saves;
mod selfupdate;
mod store;
mod updater;

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use store::{Fork, Library, Session, Settings, Source};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Listener, Manager, RunEvent, State, WebviewWindowBuilder};

pub struct AppState {
    pub data_dir: PathBuf,
    pub lib: Mutex<Library>,
    pub run: Mutex<Option<runner::Running>>,
    /// Console lines per fork, kept while the window is closed (tray mode).
    pub console: Mutex<HashMap<String, VecDeque<runner::Line>>>,
    /// The fork whose update is building, if any.
    pub updating: Mutex<Option<String>>,
    /// The window was closed to the tray for a game: bring it back when the game ends.
    pub hidden_for_game: AtomicBool,
}

impl AppState {
    pub fn new(data_dir: PathBuf, lib: Library) -> Self {
        AppState {
            data_dir,
            lib: Mutex::new(lib),
            run: Mutex::new(None),
            console: Mutex::new(HashMap::new()),
            updating: Mutex::new(None),
            hidden_for_game: AtomicBool::new(false),
        }
    }
}

type St<'a> = State<'a, Arc<AppState>>;

fn save(state: &AppState, lib: &Library) -> Result<Library, String> {
    store::save(&state.data_dir, lib)?;
    Ok(lib.clone())
}

fn fork_of(state: &AppState, id: &str) -> Result<Fork, String> {
    state.lib.lock().unwrap().forks.iter().find(|f| f.id == id).cloned().ok_or_else(|| "no such build".into())
}

fn idle(state: &AppState) -> Result<(), String> {
    if state.run.lock().unwrap().is_some() {
        return Err("stop the game first".into());
    }
    if let Some(u) = state.updating.lock().unwrap().as_ref() {
        return Err(format!("{u} is updating: wait for it"));
    }
    Ok(())
}

/// Re-reads what detection knows (paths, modes, version) and fills in what is missing (source, hero).
fn refresh_forks(state: &AppState) -> bool {
    let imported = import_pending(state);
    let snapshot = state.lib.lock().unwrap().forks.clone();
    // An update in progress writes the label itself, before its version is on record.
    let updating = state.updating.lock().unwrap().is_some();
    let mut fresh = vec![];
    for f in snapshot {
        let mut g = f.clone();
        // The versions a label and a name may still show after an update by 0.1.2 or earlier.
        let mut stale = vec![];
        if let Some(s) = g.source.as_ref().filter(|_| !updating) {
            if let Some(said) = updater::repair_label(Path::new(&g.path), s) {
                stale.push((said, s.branch.clone()));
                if let Some(prev) = s.previous.as_deref().and_then(|p| Path::new(p).file_name()) {
                    stale.push((prev.to_string_lossy().into_owned(), s.branch.clone()));
                }
            }
        }
        if let Ok(d) = detect::detect(&f.path) {
            let n = d.fork;
            g.family = n.family;
            g.version = n.version.or(g.version);
            g.log_path = n.log_path;
            g.data_dir = n.data_dir;
            g.game_dir = n.game_dir;
            if !n.modes.is_empty() {
                g.modes = n.modes;
                if !g.modes.iter().any(|m| m.id == g.default_mode) {
                    g.default_mode = n.default_mode;
                }
            }
        }
        // Installed before 0.1.2, which wrote these only at the first start.
        if g.modes.iter().any(|m| !Path::new(&g.path).join(&m.script).exists()) {
            let _ = runner::deploy(&g.family, Path::new(&g.path));
        }
        if g.source.is_none() {
            g.source = updater::detect_source(Path::new(&g.path), &g.family);
        }
        fresh.push((g, stale));
    }
    let mut lib = state.lib.lock().unwrap();
    let mut changed = false;
    for (g, stale) in fresh {
        if let Some(f) = lib.forks.iter_mut().find(|f| f.id == g.id) {
            // Playtime and art may have changed meanwhile: copy detection's fields only.
            let before = serde_json::to_string(&*f).unwrap_or_default();
            f.family = g.family;
            f.version = g.version;
            for (old, new) in &stale {
                f.name = updater::rename_version(&f.name, old, new);
            }
            f.log_path = g.log_path;
            f.data_dir = g.data_dir;
            f.game_dir = g.game_dir;
            f.modes = g.modes;
            f.default_mode = g.default_mode;
            if f.source.is_none() {
                f.source = g.source;
            }
            changed |= before != serde_json::to_string(&*f).unwrap_or_default();
        }
    }
    let data = state.data_dir.clone();
    changed |= art::assign_missing(&mut lib, &data);
    if changed {
        let _ = store::save(&state.data_dir, &lib);
    }
    changed || imported
}

/// Where new builds go: the folder picked in Settings, or beside the builds already in the library,
/// or `builds\` beside the launcher.
fn builds_root(state: &AppState) -> PathBuf {
    let lib = state.lib.lock().unwrap();
    if let Some(d) = lib.settings.builds_dir.as_deref().filter(|d| !d.trim().is_empty()) {
        return PathBuf::from(d);
    }
    let beside = lib.forks.iter().rev().filter_map(|f| Path::new(&f.path).parent()).find(|p| p.is_dir() && p.parent().is_some());
    beside.map(Path::to_path_buf).unwrap_or_else(|| state.data_dir.parent().unwrap_or(Path::new(".")).join("builds"))
}

#[tauri::command]
fn builds_dir(state: St) -> String {
    builds_root(&state).to_string_lossy().into_owned()
}

/// Adds forks the autobuilder finished while their library entry got lost.
fn import_pending(state: &AppState) -> bool {
    let root = builds_root(state);
    let mut any = false;
    for (dir, name) in autobuild::pending(&root) {
        let path = dir.to_string_lossy().into_owned();
        let Ok(d) = detect::detect(&path) else { continue };
        let mut f = d.fork;
        if !name.is_empty() {
            f.name = name;
        }
        f.source = updater::detect_source(&dir, &f.family);
        let mut lib = state.lib.lock().unwrap();
        if !lib.forks.iter().any(|x| x.path.eq_ignore_ascii_case(&path)) {
            let id = insert_fork(&mut lib, f);
            lib.selected = Some(id);
        }
        if store::save(&state.data_dir, &lib).is_ok() {
            let _ = fs::remove_file(dir.join(autobuild::PENDING));
            any = true;
        }
    }
    any
}

// ---------- window / tray ----------

/// Set once the app is up: a second launcher's "show yourself" goes through it.
static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// Re-reads the logs for missed or over-long sessions; tells the window if playtime changed.
fn reconcile_later(app: &AppHandle, state: &Arc<AppState>) {
    let (app, st) = (app.clone(), state.clone());
    thread::spawn(move || {
        let busy = st.run.lock().unwrap().as_ref().map(|r| r.info.fork_id.clone());
        if history::reconcile(&st.data_dir, &st.lib, busy.as_deref()) {
            let _ = app.emit("library-changed", ());
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    if let Some(cfg) = app.config().app.windows.first().cloned() {
        if let Ok(w) = WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
            let _ = w.set_focus();
        }
    }
}

/// Closes the window entirely (not just hidden), so the web view's processes and memory go away.
fn close_to_tray(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.destroy();
    }
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Mist Launcher", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop game", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &stop, &quit])?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("Mist Launcher")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "show" => show_main(app),
            "stop" => {
                let st = app.state::<Arc<AppState>>();
                let _ = runner::stop(&st);
            }
            "quit" => {
                let st = app.state::<Arc<AppState>>();
                st.hidden_for_game.store(false, Ordering::Release);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn set_tray_tip(app: &AppHandle, text: &str) {
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_tooltip(Some(text));
    }
}

// ---------- library ----------

#[tauri::command]
fn get_library(state: St) -> Library {
    state.lib.lock().unwrap().clone()
}

#[tauri::command(async)]
fn detect_folder(path: String) -> Result<detect::Detected, String> {
    detect::detect(&path)
}

#[tauri::command(async)]
fn scan_folder(path: String) -> Vec<detect::Detected> {
    detect::scan(&path)
}

#[tauri::command(async)]
fn add_forks(app: AppHandle, state: St, forks: Vec<Fork>) -> Result<Library, String> {
    // Source lookup runs git: do it before taking the lock.
    let forks: Vec<Fork> = forks
        .into_iter()
        .map(|mut f| {
            f.source = updater::detect_source(Path::new(&f.path), &f.family);
            if let Err(e) = runner::deploy(&f.family, Path::new(&f.path)) {
                eprintln!("{}: start files: {e}", f.name);
            }
            f
        })
        .collect();
    let mut lib = state.lib.lock().unwrap();
    let mut last = None;
    for f in forks {
        if lib.forks.iter().any(|x| x.path.eq_ignore_ascii_case(&f.path)) {
            continue;
        }
        last = Some(insert_fork(&mut lib, f));
    }
    if last.is_some() {
        lib.selected = last;
    }
    let data = state.data_dir.clone();
    art::assign_missing(&mut lib, &data);
    let saved = save(&state, &lib)?;
    drop(lib);
    // What was played before the build was added is in its logs.
    reconcile_later(&app, state.inner());
    Ok(saved)
}

/// Adds a fork under a free id and returns the id.
pub(crate) fn insert_fork(lib: &mut Library, mut f: Fork) -> String {
    let base = if f.id.is_empty() { detect::slug(&f.name) } else { f.id.clone() };
    let mut id = base.clone();
    let mut n = 2;
    while lib.forks.iter().any(|x| x.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    f.id = id.clone();
    if f.added == 0 {
        f.added = chrono::Utc::now().timestamp();
    }
    lib.forks.push(f);
    id
}

/// Edits from the UI. Playtime, art and update state stay the launcher's.
#[tauri::command]
fn update_fork(state: St, fork: Fork) -> Result<Library, String> {
    let mut lib = state.lib.lock().unwrap();
    let f = lib.forks.iter_mut().find(|f| f.id == fork.id).ok_or("no such build")?;
    f.name = fork.name.trim().to_string();
    if f.name.is_empty() {
        f.name = f.id.clone();
    }
    if f.modes.iter().any(|m| m.id == fork.default_mode) {
        f.default_mode = fork.default_mode;
    }
    f.intro = fork.intro;
    f.favorite = fork.favorite;
    f.save_separate = fork.save_separate;
    f.pinned = fork.pinned;
    save(&state, &lib)
}

#[tauri::command]
fn remove_fork(state: St, id: String) -> Result<Library, String> {
    if state.run.lock().unwrap().as_ref().is_some_and(|r| r.info.fork_id == id) {
        return Err("stop it before removing it".into());
    }
    let mut lib = state.lib.lock().unwrap();
    if let Some(f) = lib.forks.iter().find(|f| f.id == id) {
        for a in [&f.icon, &f.background].into_iter().flatten() {
            remove_own_art(&state.data_dir, a);
        }
    }
    lib.forks.retain(|f| f.id != id);
    if lib.selected.as_deref() == Some(&id) {
        lib.selected = lib.forks.first().map(|f| f.id.clone());
    }
    save(&state, &lib)
}

#[tauri::command]
fn select_fork(state: St, id: String) -> Result<(), String> {
    let mut lib = state.lib.lock().unwrap();
    if lib.selected.as_deref() != Some(&id) {
        lib.selected = Some(id);
        store::save(&state.data_dir, &lib)?;
    }
    Ok(())
}

fn remove_own_art(data: &Path, a: &str) {
    if Path::new(a).starts_with(data.join("art")) {
        let _ = fs::remove_file(a);
    }
}

#[tauri::command]
fn set_art(state: St, id: String, kind: String, source: Option<String>) -> Result<Library, String> {
    if kind != "icon" && kind != "background" {
        return Err("kind must be icon or background".into());
    }
    let mut lib = state.lib.lock().unwrap();
    let f = lib.forks.iter_mut().find(|f| f.id == id).ok_or("no such build")?;
    let slot = if kind == "icon" { &mut f.icon } else { &mut f.background };
    let new = match source {
        Some(src) => {
            let src = PathBuf::from(src);
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
            if !["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif"].contains(&ext.as_str()) {
                return Err("pick a png, jpg, webp, gif, bmp or avif image".into());
            }
            let dir = state.data_dir.join("art");
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let dst = dir.join(format!("{id}-{kind}-{}.{ext}", chrono::Utc::now().timestamp_millis()));
            fs::copy(&src, &dst).map_err(|e| format!("copying the image: {e}"))?;
            Some(dst.to_string_lossy().into_owned())
        }
        None => None,
    };
    if let Some(old) = slot.take() {
        remove_own_art(&state.data_dir, &old);
    }
    *slot = new;
    save(&state, &lib)
}

#[tauri::command]
fn shuffle_hero(state: St, id: String) -> Result<Library, String> {
    let mut lib = state.lib.lock().unwrap();
    let data = state.data_dir.clone();
    art::shuffle(&mut lib, &data, &id)?;
    save(&state, &lib)
}

#[tauri::command]
fn set_settings(state: St, settings: Settings) -> Result<Library, String> {
    let mut lib = state.lib.lock().unwrap();
    lib.settings = settings;
    save(&state, &lib)
}

// ---------- running ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchResult {
    run: Option<runner::RunInfo>,
    conflict: Option<saves::Conflict>,
}

/// Checks, then the save sync, then the start. `sync`: None, "take" or "keep" (the answer to a conflict).
#[tauri::command(async)]
fn launch(app: AppHandle, state: St, id: String, mode: String, sync: Option<String>) -> Result<LaunchResult, String> {
    let state: Arc<AppState> = state.inner().clone();
    idle(&state)?;
    let fork = fork_of(&state, &id)?;
    // One game at a time, even one started from its .cmd: two would fight over the save.
    if let Some(e) = runner::outside_game(&state.lib.lock().unwrap()) {
        return Err(e);
    }
    runner::preflight(&fork)?;
    runner::clear_history(&state, &id);

    let lib = state.lib.lock().unwrap().clone();
    match saves::before_launch(&state.data_dir, &lib, &fork, sync.as_deref())? {
        saves::SyncOutcome::Conflict(c) => return Ok(LaunchResult { run: None, conflict: Some(c) }),
        saves::SyncOutcome::Copied { from, newest } => {
            let when = newest
                .and_then(|n| chrono::DateTime::from_timestamp(n, 0))
                .map(|d| d.with_timezone(&chrono::Local).format("%d %b %H:%M").to_string())
                .unwrap_or_default();
            runner::say(&app, &state, &id, "info", format!("⇄ save from {} ({when}) copied in; this build's save was backed up first", from.join(" / ")));
        }
        saves::SyncOutcome::Nothing => {}
    }

    let info = runner::launch(&app, &state, &fork, &mode)?;
    set_tray_tip(&app, &format!("Mist Launcher · playing {} ({})", fork.name, info.mode_label));
    if lib.settings.tray_while_playing {
        let app2 = app.clone();
        let st = state.clone();
        thread::spawn(move || {
            // Long enough to see it start; then the window goes and its memory with it.
            thread::sleep(Duration::from_millis(2500));
            if st.run.lock().unwrap().is_some() {
                st.hidden_for_game.store(true, Ordering::Release);
                let app3 = app2.clone();
                let _ = app2.run_on_main_thread(move || close_to_tray(&app3));
            }
        });
    }
    Ok(LaunchResult { run: Some(info), conflict: None })
}

#[tauri::command]
fn stop(state: St) -> Result<(), String> {
    runner::stop(&state)
}

#[tauri::command]
fn run_state(state: St) -> Option<runner::RunInfo> {
    state.run.lock().unwrap().as_ref().map(|r| r.info.clone())
}

#[tauri::command]
fn updating(state: St) -> Option<String> {
    state.updating.lock().unwrap().clone()
}

#[tauri::command]
fn sessions(state: St) -> Vec<Session> {
    store::load_sessions(&state.data_dir)
}

/// Sessions from another copy of the launcher, then the logs again for what neither of them saw.
#[tauri::command(async)]
fn import_history(state: St, path: String) -> Result<history::Imported, String> {
    let lib = state.lib.lock().unwrap().clone();
    let done = history::import(&state.data_dir, &lib, Path::new(&path))?;
    let busy = state.run.lock().unwrap().as_ref().map(|r| r.info.fork_id.clone());
    history::reconcile(&state.data_dir, &state.lib, busy.as_deref());
    Ok(done)
}

/// This start's console lines, or the end of the build's last log when there are none.
#[tauri::command(async)]
fn console_history(state: St, id: String) -> Vec<runner::Line> {
    let now = runner::history(&state, &id);
    let running = state.run.lock().unwrap().as_ref().is_some_and(|r| r.info.fork_id == id);
    if !now.is_empty() || running {
        return now;
    }
    let lib = state.lib.lock().unwrap().clone();
    runner::last_log(&state.data_dir, &lib, &id)
}

#[tauri::command]
fn clear_console(state: St, id: String) {
    runner::clear_history(&state, &id)
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    // A log that isn't written yet: its folder.
    let target = if p.exists() { p } else { p.parent().filter(|d| p.is_absolute() && d.is_dir()).map(Path::to_path_buf).ok_or("that folder or file is gone")? };
    let mut c = std::process::Command::new("explorer.exe");
    if target.is_file() {
        c.arg(format!("/select,{}", target.display()));
    } else {
        c.arg(&target);
    }
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_data_dir(state: St) -> String {
    state.data_dir.to_string_lossy().into_owned()
}

#[tauri::command]
fn placeholders_dir(state: St) -> String {
    art::placeholders_dir(&state.data_dir).to_string_lossy().into_owned()
}

// ---------- saves ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveOverview {
    locations: Vec<saves::Location>,
    backups: Vec<saves::Backup>,
}

#[tauri::command(async)]
fn save_overview(state: St) -> SaveOverview {
    let lib = state.lib.lock().unwrap().clone();
    SaveOverview { locations: saves::locations(&lib), backups: saves::backups(&state.data_dir) }
}

#[tauri::command(async)]
fn transfer_save(state: St, from: String, to: String) -> Result<(), String> {
    idle(&state)?;
    let lib = state.lib.lock().unwrap().clone();
    saves::transfer(&state.data_dir, &lib, &from, &to)
}

#[tauri::command(async)]
fn restore_save(state: St, path: String) -> Result<(), String> {
    idle(&state)?;
    let lib = state.lib.lock().unwrap().clone();
    saves::restore(&state.data_dir, &lib, &path)
}

// ---------- ini ----------

fn not_running(state: &AppState, id: &str) -> Result<(), String> {
    if state.run.lock().unwrap().as_ref().is_some_and(|r| r.info.fork_id == id) {
        return Err("this build is running: change its settings in the game (F10) or after it stops".into());
    }
    Ok(())
}

#[tauri::command(async)]
fn ini_read(state: St, id: String) -> Result<Vec<ini::IniFile>, String> {
    Ok(ini::read(&fork_of(&state, &id)?))
}

#[tauri::command(async)]
fn ini_write(state: St, id: String, file: String, changes: Vec<ini::Change>) -> Result<Vec<ini::IniFile>, String> {
    not_running(&state, &id)?;
    let fork = fork_of(&state, &id)?;
    ini::write(&state.data_dir, &fork, &file, &changes)?;
    Ok(ini::read(&fork))
}

#[tauri::command(async)]
fn ini_snapshots(state: St, id: String) -> Vec<ini::Snapshot> {
    ini::snapshots(&state.data_dir, &id)
}

#[tauri::command(async)]
fn ini_restore(state: St, id: String, path: String) -> Result<Vec<ini::IniFile>, String> {
    not_running(&state, &id)?;
    let fork = fork_of(&state, &id)?;
    ini::restore(&state.data_dir, &fork, &path)?;
    Ok(ini::read(&fork))
}

/// The game folder for every larp-family fork at once. Returns one line per fork.
#[tauri::command(async)]
fn set_game_dir_all(state: St, path: String) -> Result<Vec<String>, String> {
    idle(&state)?;
    let p = PathBuf::from(path.trim().trim_matches('"'));
    if !p.join("game_scarlett_master.exe").is_file() {
        return Err(format!("no game_scarlett_master.exe in {}", p.display()));
    }
    let dir = p.to_string_lossy().into_owned();
    let forks = state.lib.lock().unwrap().forks.clone();
    let mut report = vec![];
    for f in forks.iter().filter(|f| f.family == "larp" || f.family == "gimzzy" || f.family == "dilih" || f.family == "vodka" || f.family == "clancy") {
        match ini::set_game_dir(&state.data_dir, f, &dir) {
            Ok(true) => report.push(format!("{}: set", f.name)),
            Ok(false) => report.push(format!("{}: has no game folder setting", f.name)),
            Err(e) => report.push(format!("{}: {e}", f.name)),
        }
    }
    for f in forks.iter().filter(|f| f.family == "darner") {
        report.push(format!("{}: its Play-*.cmd scripts carry the path themselves", f.name));
    }
    refresh_forks(&state);
    Ok(report)
}

// ---------- updates ----------

#[tauri::command(async)]
fn check_updates(state: St) -> Library {
    updater::check_all(&state);
    state.lib.lock().unwrap().clone()
}

#[tauri::command]
fn start_update(app: AppHandle, state: St, id: String, as_new: Option<updater::AsNew>) -> Result<(), String> {
    updater::start(&app, &state, &id, as_new)
}

// ---------- mods ----------

/// Mods can only change while no game runs: a loaded file can't be moved, and half a set of mods
/// is what corrupts a run. Some(why) = locked.
fn mods_lock(state: &AppState) -> Option<String> {
    if state.run.lock().unwrap().is_some() {
        return Some("Locked while the game is running".into());
    }
    if state.updating.lock().unwrap().is_some() {
        return Some("Locked while a build is being updated".into());
    }
    let lib = state.lib.lock().unwrap().clone();
    runner::outside_game(&lib).map(|e| format!("Locked: {e}"))
}

fn mods_free(state: &AppState) -> Result<(), String> {
    mods_lock(state).map_or(Ok(()), Err)
}

#[tauri::command(async)]
fn mods_list(state: St, id: String) -> Result<mods::ModList, String> {
    Ok(mods::list(&fork_of(&state, &id)?, mods_lock(&state)))
}

#[tauri::command(async)]
fn mods_set(state: St, id: String, mod_id: String, on: bool) -> Result<mods::ModList, String> {
    mods_free(&state)?;
    let f = fork_of(&state, &id)?;
    mods::set_enabled(&f, &mod_id, on)?;
    Ok(mods::list(&f, None))
}

#[tauri::command(async)]
fn mods_fit(state: St, from: String, to: String) -> Result<Vec<mods::Fit>, String> {
    Ok(mods::fits(&fork_of(&state, &from)?, &fork_of(&state, &to)?))
}

#[tauri::command(async)]
fn mods_transfer(state: St, from: String, to: String, ids: Vec<String>) -> Result<Vec<String>, String> {
    mods_free(&state)?;
    mods::transfer(&fork_of(&state, &from)?, &fork_of(&state, &to)?, &ids)
}

#[tauri::command(async)]
fn mods_install(state: St, id: String, paths: Vec<String>) -> Result<Vec<String>, String> {
    mods_free(&state)?;
    mods::install(&fork_of(&state, &id)?, &paths)
}

// ---------- tune and troubleshoot ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Tune {
    advice: knowledge::Advice,
    missing: Vec<String>,
}

#[tauri::command(async)]
fn tune(state: St, id: String) -> Result<Tune, String> {
    let f = fork_of(&state, &id)?;
    Ok(Tune { missing: runtimes::missing(&f), advice: knowledge::advice(&f, hw::detect()) })
}

/// Windows' per-app graphics choice for this build's exe.
#[tauri::command(async)]
fn set_fast_gpu(state: St, id: String, on: bool) -> Result<(), String> {
    let exe = mods::game_exe(&fork_of(&state, &id)?).ok_or("the build's exe is missing")?;
    hw::set_fast_gpu(&exe, on)
}

#[tauri::command]
fn get_runtimes(app: AppHandle, state: St, id: String) -> Result<(), String> {
    if state.run.lock().unwrap().is_some() {
        return Err("stop the game first".into());
    }
    let f = fork_of(&state, &id)?;
    runtimes::start(&app, &state, f)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnosis {
    exit_code: Option<i32>,
    findings: Vec<knowledge::Finding>,
    report: String,
}

#[tauri::command(async)]
fn diagnose(state: St, id: String) -> Result<Diagnosis, String> {
    let f = fork_of(&state, &id)?;
    let (exit_code, findings, log) = cli::diagnose(&state.data_dir, &f);
    let report = knowledge::report(&f, exit_code, &findings, &mods::enabled_names(&f), &log);
    Ok(Diagnosis { exit_code, findings, report })
}

/// Opens a link in the browser: only the project's own pages and the sources the app itself names.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    let ours = url.strip_prefix(selfupdate::REPO).is_some_and(|r| r.is_empty() || r.starts_with('/')) && url.chars().all(|c| c.is_ascii_alphanumeric() || "/:._-#".contains(c));
    if !ours && !knowledge::known_link(&url) {
        return Err("not a link the launcher knows".into());
    }
    std::process::Command::new("explorer.exe").arg(&url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ---------- the launcher itself ----------

#[tauri::command(async)]
fn self_check() -> Result<selfupdate::SelfStatus, String> {
    selfupdate::check()
}

#[tauri::command(async)]
fn self_update(app: AppHandle, state: St) -> Result<String, String> {
    idle(&state)?;
    let tag = selfupdate::install(&state.data_dir)?;
    app.exit(0);
    Ok(tag)
}

/// Every run of every fork read from their logs (parsed once, then cached).
#[tauri::command(async)]
fn perf_runs(state: St) -> Vec<perf::Run> {
    let lib = state.lib.lock().unwrap().clone();
    perf::runs(&state.data_dir, &lib)
}

/// What one run ran with (header, settings snapshot, memory peaks, warnings), for the run info view.
#[tauri::command(async)]
fn run_details(state: St, file: String) -> Result<perf::RunDetails, String> {
    // Only logs of builds in the library are read.
    let lib = state.lib.lock().unwrap().clone();
    if !perf::runs(&state.data_dir, &lib).iter().any(|r| r.file == file) {
        return Err("not a run of a build in the library".into());
    }
    Ok(perf::details(std::path::Path::new(&file)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoLookup {
    #[serde(flatten)]
    info: autobuild::RepoInfo,
    /// The tag or branch the link itself named (a release page link names one).
    picked: Option<String>,
}

#[tauri::command(async)]
fn inspect_repo(state: St, link: String) -> Result<RepoLookup, String> {
    let (info, picked) = autobuild::inspect(&state, &link)?;
    Ok(RepoLookup { info, picked })
}

#[tauri::command]
fn add_from_repo(app: AppHandle, state: St, request: autobuild::Request) -> Result<(), String> {
    autobuild::start(&app, &state, request)
}

#[tauri::command]
fn rollback(state: St, id: String) -> Result<String, String> {
    updater::rollback(&state, &id)
}

#[tauri::command(async)]
fn set_source(state: St, id: String, source: Option<Source>) -> Result<Library, String> {
    let source = match source {
        Some(mut s) => {
            if s.track != "release" && !Path::new(&s.repo).join(".git").exists() {
                return Err(format!("{} is not a git repo", s.repo));
            }
            s.available = None;
            s.last_error = None;
            Some(s)
        }
        None => None,
    };
    let mut lib = state.lib.lock().unwrap();
    let f = lib.forks.iter_mut().find(|f| f.id == id).ok_or("no such build")?;
    let previous = f.source.as_ref().and_then(|s| s.previous.clone());
    f.source = source.map(|mut s| {
        s.previous = previous;
        s
    });
    save(&state, &lib)
}

/// Where a build that came from a release download gets its updates.
#[tauri::command(async)]
fn set_address(state: St, id: String, url: String) -> Result<Library, String> {
    let fork = fork_of(&state, &id)?;
    let new = match &fork.source {
        Some(src) if src.track == "release" => updater::new_address(src, &url)?,
        Some(_) => return Err("this build is updated from its source folder: use Edit".into()),
        None => updater::first_address(fork.version.as_deref(), &url)?,
    };
    if state.updating.lock().unwrap().is_some() {
        return Err("a build is being updated: wait for it".into());
    }
    let mut lib = state.lib.lock().unwrap();
    lib.forks.iter_mut().find(|f| f.id == id).ok_or("no such build")?.source = Some(new);
    save(&state, &lib)
}

/// Takes away where a build gets its updates: no more checks or updates for it. Files kept by
/// earlier updates stay in its update-backup folder.
#[tauri::command(async)]
fn remove_address(state: St, id: String) -> Result<Library, String> {
    if state.updating.lock().unwrap().is_some() {
        return Err("a build is being updated: wait for it".into());
    }
    let mut lib = state.lib.lock().unwrap();
    lib.forks.iter_mut().find(|f| f.id == id).ok_or("no such build")?.source = None;
    save(&state, &lib)
}

#[tauri::command(async)]
fn detect_source(state: St, id: String) -> Option<Source> {
    let f = fork_of(&state, &id).ok()?;
    updater::detect_source(Path::new(&f.path), &f.family)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli::handle(&args, &store::data_dir()) {
        std::process::exit(code);
    }
    // Just updated: the version that started this one is still closing.
    if let Some(pid) = args.get(1).filter(|_| args[0] == "--after-update").and_then(|p| p.parse().ok()) {
        procs::wait_for_exit(pid, 20_000);
    }
    // One launcher at a time: a second start just brings the first one's window up.
    if !procs::single_instance(|| {
        if let Some(app) = APP.get() {
            let h = app.clone();
            let _ = app.run_on_main_thread(move || show_main(&h));
        }
    }) {
        return;
    }
    let data_dir = store::data_dir();
    let _ = fs::create_dir_all(data_dir.join("art"));
    let lib = store::load(&data_dir);
    let state = Arc::new(AppState::new(data_dir.clone(), lib));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state.clone())
        .setup(move |app| {
            let scope = app.asset_protocol_scope();
            let _ = scope.allow_directory(data_dir.join("art"), true);
            let _ = scope.allow_directory(art::placeholders_dir(&data_dir), true);
            setup_tray(app.handle())?;
            let _ = APP.set(app.handle().clone());
            // A game the last launcher was following when it closed.
            runner::recover(app.handle(), &state);

            // Bring the window back when a game it closed for ends.
            let handle = app.handle().clone();
            app.listen_any("run-state", move |e| {
                let running = serde_json::from_str::<serde_json::Value>(e.payload()).ok().and_then(|v| v["running"].as_bool()).unwrap_or(true);
                if !running {
                    set_tray_tip(&handle, "Mist Launcher");
                    let st = handle.state::<Arc<AppState>>();
                    reconcile_later(&handle, st.inner());
                    if st.hidden_for_game.swap(false, Ordering::AcqRel) {
                        let h = handle.clone();
                        let _ = handle.run_on_main_thread(move || show_main(&h));
                    }
                }
            });

            // Background: refresh detection and heroes, then check for updates on a timer.
            let handle = app.handle().clone();
            let st = state.clone();
            thread::spawn(move || {
                if refresh_forks(&st) {
                    let _ = handle.emit("library-changed", ());
                }
                reconcile_later(&handle, &st);
                thread::sleep(Duration::from_secs(20));
                loop {
                    let (hours, due) = {
                        let lib = st.lib.lock().unwrap();
                        let h = lib.settings.update_check_hours as i64;
                        let now = chrono::Utc::now().timestamp();
                        let due = lib.forks.iter().filter_map(|f| f.source.as_ref()).any(|s| s.last_check.is_none_or(|t| now - t >= h * 3600));
                        (h, due)
                    };
                    // Not while a game runs: nothing competes with it.
                    if hours > 0 && due && st.run.lock().unwrap().is_none() && updater::check_all(&st) {
                        let _ = handle.emit("library-changed", ());
                    }
                    thread::sleep(Duration::from_secs(600));
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_library,
            perf_runs,
            run_details,
            inspect_repo,
            add_from_repo,
            detect_folder,
            scan_folder,
            add_forks,
            update_fork,
            remove_fork,
            select_fork,
            set_art,
            shuffle_hero,
            set_settings,
            launch,
            stop,
            run_state,
            updating,
            sessions,
            console_history,
            import_history,
            clear_console,
            open_path,
            get_data_dir,
            placeholders_dir,
            save_overview,
            transfer_save,
            restore_save,
            ini_read,
            ini_write,
            ini_snapshots,
            ini_restore,
            set_game_dir_all,
            check_updates,
            start_update,
            rollback,
            set_source,
            set_address,
            remove_address,
            detect_source,
            builds_dir,
            mods_list,
            mods_set,
            mods_fit,
            mods_transfer,
            mods_install,
            tune,
            set_fast_gpu,
            get_runtimes,
            diagnose,
            open_link,
            self_check,
            self_update
        ])
        .build(tauri::generate_context!())
        .expect("error while building the launcher");

    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            // The last window closing while a game runs keeps the launcher in the tray, tracking it.
            let st = app.state::<Arc<AppState>>();
            let playing = st.run.lock().unwrap().is_some() || st.hidden_for_game.load(Ordering::Acquire);
            if code.is_none() && playing {
                api.prevent_exit();
            }
        }
    });
}
