//! Downloads, through the curl.exe and tar.exe that come with Windows 10 (1803) and 11, and
//! GitHub's release API. Nothing is kept unless its SHA-256 matches the one the release lists.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Says nothing about the user or the PC.
const AGENT: &str = "mist-launcher";

/// The tool in System32, never one that happens to be earlier on PATH.
pub fn system32(exe: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(exe)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex; None when the release lists none.
    pub sha256: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub page: String,
    pub notes: String,
    pub assets: Vec<Asset>,
}

/// `owner/repo` of a GitHub link.
pub fn github_repo(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://github.com/")?;
    let mut p = rest.split('/');
    let (o, r) = (p.next()?, p.next()?.trim_end_matches(".git"));
    let ok = |s: &str| !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    (ok(o) && ok(r)).then(|| format!("{o}/{r}"))
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new(system32("curl.exe"))
        .args(["--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "-A", AGENT])
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("curl.exe: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn parse_release(v: &serde_json::Value) -> Option<Release> {
    let s = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let tag = v["tag_name"].as_str()?.to_string();
    let assets = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| Asset {
            name: s(a, "name"),
            url: s(a, "browser_download_url"),
            size: a["size"].as_u64().unwrap_or(0),
            sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase),
        })
        .filter(|a| a.url.starts_with("https://github.com/"))
        .collect();
    Some(Release { tag, page: s(v, "html_url"), notes: s(v, "body"), assets })
}

/// A release of a GitHub repo: the one for `tag`, or the latest. Ok(None) = there is none.
pub fn release(repo: &str, tag: Option<&str>) -> Result<Option<Release>, String> {
    let url = match tag {
        Some(t) => format!("https://api.github.com/repos/{repo}/releases/tags/{t}"),
        None => format!("https://api.github.com/repos/{repo}/releases/latest"),
    };
    let out = curl(&["--max-time", "40", "-H", "Accept: application/vnd.github+json", &url]).map_err(|e| format!("can't reach GitHub: {e}"))?;
    let v: serde_json::Value = serde_json::from_slice(&out).map_err(|_| "GitHub sent something unexpected".to_string())?;
    if let Some(r) = parse_release(&v) {
        return Ok(Some(r));
    }
    let msg = v["message"].as_str().unwrap_or("no answer");
    if msg == "Not Found" { Ok(None) } else { Err(format!("GitHub: {msg}")) }
}

pub fn sha256(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads an asset and checks it. A file that doesn't match is deleted.
pub fn download(a: &Asset, to: &Path) -> Result<(), String> {
    let want = a.sha256.as_deref().ok_or_else(|| format!("{} has no checksum on its release page: not downloaded", a.name))?;
    if let Some(p) = to.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let part = PathBuf::from(format!("{}.part", to.display()));
    let _ = fs::remove_file(&part);
    let res = curl(&["--fail", "--retry", "2", "--output", &part.to_string_lossy(), &a.url]).map_err(|e| format!("downloading {}: {e}", a.name)).and_then(|_| {
        let got = sha256(&part)?;
        if got == want { Ok(()) } else { Err(format!("{}: checksum mismatch (expected {want}, got {got}): deleted", a.name)) }
    });
    if res.is_err() {
        let _ = fs::remove_file(&part);
        return res;
    }
    fs::rename(&part, to).map_err(|e| e.to_string())
}

/// Unpacks a zip into a new empty folder. tar.exe refuses absolute paths and `..` by itself.
pub fn unzip(zip: &Path, into: &Path) -> Result<(), String> {
    if into.exists() {
        fs::remove_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    }
    fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let out = Command::new(system32("tar.exe"))
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(into)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("tar.exe: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(format!("unpacking {}: {}", zip.display(), String::from_utf8_lossy(&out.stderr).trim())) }
}

/// The folder that really holds the package: a zip often wraps everything in one folder.
pub fn content_root(dir: &Path) -> PathBuf {
    let v: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    match v.as_slice() {
        [one] if one.path().is_dir() && !["bin", "data"].contains(&one.file_name().to_string_lossy().to_lowercase().as_str()) => one.path(),
        _ => dir.to_path_buf(),
    }
}

/// How well a release zip fits this PC: None = not a Windows package (or for another card's maker).
fn score(name: &str, vendor: &str) -> Option<i32> {
    let n = name.to_lowercase();
    if !n.ends_with(".zip") || ["linux", "macos", "source", "symbols", "pdb"].iter().any(|w| n.contains(w)) {
        return None;
    }
    let has = |w: &str| n.split(|c: char| !c.is_ascii_alphanumeric()).any(|p| p == w);
    let mut s = 0;
    for (word, v) in [("amd", "amd"), ("arc", "intel"), ("intel", "intel")] {
        if has(word) {
            if v != vendor {
                return None;
            }
            s += 4;
        }
    }
    if has("full") {
        s += 3;
    }
    if has("update") {
        s -= 3;
    }
    if n.contains("win") {
        s += 1;
    }
    Some(s)
}

/// The release's zip for this PC: the full Windows package, the card maker's own one where there is one.
pub fn best_asset<'a>(assets: &'a [Asset], vendor: &str) -> Option<&'a Asset> {
    assets.iter().filter_map(|a| Some((score(&a.name, vendor)?, a))).max_by_key(|(s, _)| *s).map(|(_, a)| a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(name: &str) -> Asset {
        Asset { name: name.into(), url: String::new(), size: 0, sha256: None }
    }

    #[test]
    fn picks_the_right_zip() {
        let v: Vec<Asset> = [
            "larp-v1.3.1-amd-windows-amd-FULL.zip",
            "larp-v1.3.1-arc-windows-arc-FULL.zip",
            "larp-v1.3.1-linux-linux-FULL.zip",
            "larp-v1.3.1-windows-UPDATE.zip",
            "larp-v1.3.1-windows-FULL.zip",
            "SHA256SUMS.txt",
        ]
        .map(a)
        .into();
        assert_eq!(best_asset(&v, "nvidia").unwrap().name, "larp-v1.3.1-windows-FULL.zip");
        assert_eq!(best_asset(&v, "amd").unwrap().name, "larp-v1.3.1-amd-windows-amd-FULL.zip");
        assert_eq!(best_asset(&v, "intel").unwrap().name, "larp-v1.3.1-arc-windows-arc-FULL.zip");
        let w: Vec<Asset> = ["SHA256SUMS.txt", "VODKA-Setup.exe", "vodka-win64.zip"].map(a).into();
        assert_eq!(best_asset(&w, "nvidia").unwrap().name, "vodka-win64.zip");
        assert!(best_asset(&[a("darner.exe")], "nvidia").is_none());
    }

    #[test]
    fn repo_links() {
        assert_eq!(github_repo("https://github.com/larpcity/larp.git").as_deref(), Some("larpcity/larp"));
        assert_eq!(github_repo("https://github.com/o/r/releases/tag/v1").as_deref(), Some("o/r"));
        assert!(github_repo("https://example.com/o/r").is_none());
        assert!(github_repo("https://github.com/o/r&calc").is_none());
    }

    #[test]
    fn reads_a_release() {
        let v = serde_json::json!({"tag_name":"v1","html_url":"p","assets":[
            {"name":"a.zip","browser_download_url":"https://github.com/o/r/a.zip","size":3,"digest":"sha256:AB"},
            {"name":"evil","browser_download_url":"http://x/y","size":1}]});
        let r = parse_release(&v).unwrap();
        assert_eq!((r.assets.len(), r.assets[0].sha256.as_deref()), (1, Some("ab")));
        assert!(parse_release(&serde_json::json!({"message":"Not Found"})).is_none());
    }

    #[test]
    fn hashes_a_file() {
        let p = std::env::temp_dir().join(format!("mist-sha-{}", std::process::id()));
        fs::write(&p, "abc").unwrap();
        assert_eq!(sha256(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = fs::remove_file(p);
    }
}
