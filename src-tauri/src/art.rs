//! Placeholder hero images: every fork gets one of the images in `placeholders\` (beside the exe)
//! the first time it is seen, and keeps it until the user picks their own background. The least-used
//! image is picked first, so forks look different from each other. Images dropped into the folder
//! later join the pool.

use crate::store::{Fork, Library};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const EXTS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif"];

pub fn placeholders_dir(data_dir: &Path) -> PathBuf {
    data_dir.parent().unwrap_or(Path::new(".")).join("placeholders")
}

pub fn list(data_dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(placeholders_dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// A small, good-enough random number: no extra crate for picking a picture.
fn random(salt: &str) -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64;
    let mut h: u64 = 0xcbf29ce484222325 ^ nanos;
    for b in salt.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51afd7ed558ccd);
    h ^ (h >> 33)
}

fn pick(pool: &[String], used: &HashMap<String, usize>, avoid: Option<&str>, salt: &str) -> Option<String> {
    let candidates: Vec<&String> = pool.iter().filter(|p| Some(p.as_str()) != avoid).collect();
    let candidates = if candidates.is_empty() { pool.iter().collect() } else { candidates };
    let least = candidates.iter().map(|p| used.get(*p).copied().unwrap_or(0)).min()?;
    let best: Vec<&&String> = candidates.iter().filter(|p| used.get(**p).copied().unwrap_or(0) == least).collect();
    best.get((random(salt) % best.len() as u64) as usize).map(|p| (**p).clone())
}

fn usage(forks: &[Fork]) -> HashMap<String, usize> {
    let mut used = HashMap::new();
    for f in forks {
        if let Some(p) = &f.placeholder {
            *used.entry(p.clone()).or_insert(0) += 1;
        }
    }
    used
}

/// Gives a placeholder to every fork without one (or whose image was deleted). Returns true if any changed.
pub fn assign_missing(lib: &mut Library, data_dir: &Path) -> bool {
    let pool = list(data_dir);
    if pool.is_empty() {
        return false;
    }
    let mut changed = false;
    for i in 0..lib.forks.len() {
        let ok = lib.forks[i].placeholder.as_ref().is_some_and(|p| Path::new(p).is_file());
        if !ok {
            let used = usage(&lib.forks);
            lib.forks[i].placeholder = pick(&pool, &used, None, &lib.forks[i].id);
            changed = true;
        }
    }
    changed
}

/// Another placeholder for one fork (the Shuffle button).
pub fn shuffle(lib: &mut Library, data_dir: &Path, id: &str) -> Result<(), String> {
    let pool = list(data_dir);
    if pool.is_empty() {
        return Err(format!("no images in {}", placeholders_dir(data_dir).display()));
    }
    let used = usage(&lib.forks);
    let f = lib.forks.iter_mut().find(|f| f.id == id).ok_or("no such build")?;
    f.placeholder = pick(&pool, &used, f.placeholder.as_deref(), &f.id);
    Ok(())
}
