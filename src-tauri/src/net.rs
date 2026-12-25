//! Downloads, through the curl.exe and tar.exe that come with Windows 10 (1803) and 11, and
//! the release API of GitHub or a Forgejo/Gitea site. Nothing is kept unless its SHA-256 matches the one the release lists.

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
    release_repo(url).filter(|r| r.split('/').count() == 2)
}

/// The project behind a link, as `release` takes it: `owner/repo` on GitHub, `host/owner/repo` on
/// another site (Forgejo and Gitea answer the same way).
pub fn release_repo(url: &str) -> Option<String> {
    let mut p = url.trim().strip_prefix("https://")?.split('/');
    let (h, o, r) = (p.next()?.to_lowercase(), p.next()?, p.next()?.trim_end_matches(".git"));
    let ok = |s: &str| !s.is_empty() && !s.starts_with(['-', '.']) && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !ok(&h) || !h.contains('.') || !ok(o) || !ok(r) {
        return None;
    }
    Some(if h == "github.com" { format!("{o}/{r}") } else { format!("{h}/{o}/{r}") })
}

/// (site, owner/repo) of what `release_repo` gave.
fn site(repo: &str) -> (&str, &str) {
    match repo.split_once('/') {
        Some((h, rest)) if rest.contains('/') => (h, rest),
        _ => ("github.com", repo),
    }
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

fn parse_release(v: &serde_json::Value, host: &str) -> Option<Release> {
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
        .filter(|a| a.url.starts_with(&format!("https://{host}/")))
        .collect();
    Some(Release { tag, page: s(v, "html_url"), notes: s(v, "body"), assets })
}

/// A release of a project (see `release_repo`): the one for `tag`, or the latest. Ok(None) = there is none.
pub fn release(repo: &str, tag: Option<&str>) -> Result<Option<Release>, String> {
    let (host, path) = site(repo);
    let github = host == "github.com";
    let (name, api, accept) = if github {
        ("GitHub", "https://api.github.com/repos".to_string(), "Accept: application/vnd.github+json")
    } else {
        (host, format!("https://{host}/api/v1/repos"), "Accept: application/json")
    };
    let url = match tag {
        Some(t) => format!("{api}/{path}/releases/tags/{t}"),
        None => format!("{api}/{path}/releases/latest"),
    };
    let out = curl(&["--max-time", "40", "-H", accept, &url]).map_err(|e| format!("can't reach {name}: {e}"))?;
    let v: serde_json::Value = serde_json::from_slice(&out).map_err(|_| format!("{name} sent something unexpected"))?;
    if let Some(r) = parse_release(&v, host) {
        return Ok(Some(r));
    }
    let msg = v["message"].as_str().unwrap_or("no answer");
    if msg == "Not Found" || (!github && msg.contains("couldn't be found")) { Ok(None) } else { Err(format!("{name}: {msg}")) }
}

/// Checksums from a `sha256sum` list, for the files the site gives none for.
fn apply_sums(assets: &mut [Asset], sums: &str) {
    for l in sums.lines() {
        let Some((hash, name)) = l.trim().split_once(char::is_whitespace) else { continue };
        let name = name.trim_start().trim_start_matches('*');
        if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            for a in assets.iter_mut().filter(|a| a.name == name && a.sha256.is_none()) {
                a.sha256 = Some(hash.to_lowercase());
            }
        }
    }
}

/// Forgejo lists no checksums itself: take them from the release's own SHA256SUMS.txt.
pub fn add_checksums(r: &mut Release) -> Result<(), String> {
    if r.assets.iter().all(|a| a.sha256.is_some()) {
        return Ok(());
    }
    if let Some(url) = r.assets.iter().find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt")).map(|a| a.url.clone()) {
        let out = curl(&["--fail", "--max-time", "40", "--max-filesize", "1000000", &url]).map_err(|e| format!("downloading the checksums: {e}"))?;
        apply_sums(&mut r.assets, &String::from_utf8_lossy(&out));
    }
    Ok(())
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

/// Downloads an asset and checks it. A file that doesn't match is deleted; one that is already
/// there and matches is used. What a broken connection left is continued, also at the next try.
pub fn download(a: &Asset, to: &Path, log: &dyn Fn(String)) -> Result<(), String> {
    let want = a.sha256.as_deref().ok_or_else(|| format!("{} has no checksum on its release page: not downloaded", a.name))?;
    if to.is_file() && sha256(to).is_ok_and(|h| h == want) {
        return Ok(());
    }
    if let Some(p) = to.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    // Named after the checksum: the start of another version is never continued.
    let part = PathBuf::from(format!("{}.{}.part", to.display(), want.get(..12).unwrap_or(want)));
    let size = || fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut tries = 0;
    while a.size == 0 || size() != a.size {
        if size() > a.size {
            let _ = fs::remove_file(&part);
        }
        let before = size();
        match fetch(&a.url, &part, a.size, log) {
            Ok(()) => break,
            Err((code, e)) => {
                if code == Some(33) {
                    let _ = fs::remove_file(&part); // the site can't continue a file
                }
                // A try that got further doesn't count.
                tries = if size() > before { 1 } else { tries + 1 };
                if tries > 3 {
                    return Err(format!("downloading {}: {e}", a.name));
                }
                log(format!("the connection broke ({e}): continuing…"));
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        }
    }
    let got = sha256(&part)?;
    if got != want {
        let _ = fs::remove_file(&part);
        return Err(format!("{}: checksum mismatch (expected {want}, got {got}): deleted", a.name));
    }
    let _ = fs::remove_file(to);
    fs::rename(&part, to).map_err(|e| e.to_string())
}

/// One go at a file, from where `part` ends. Says how far it is every 20 seconds.
fn fetch(url: &str, part: &Path, total: u64, log: &dyn Fn(String)) -> Result<(), (Option<i32>, String)> {
    let mut child = Command::new(system32("curl.exe"))
        .args(["--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "-A", AGENT])
        .args(["--fail", "--speed-limit", "500", "--speed-time", "60", "--continue-at", "-", "--output"])
        .arg(part)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| (None, format!("curl.exe: {e}")))?;
    let mut said = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| (None, e.to_string()))? {
            break s;
        }
        if said.elapsed().as_secs() >= 20 {
            said = std::time::Instant::now();
            let have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
            log(format!("{:.1} of {:.1} MB", have as f64 / 1e6, total as f64 / 1e6));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    if status.success() {
        return Ok(());
    }
    let mut e = String::new();
    if let Some(mut s) = child.stderr.take() {
        let _ = s.read_to_string(&mut e);
    }
    Err((status.code(), e.trim().to_string()))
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
        assert_eq!(release_repo("https://github.com/o/r").as_deref(), Some("o/r"));
        assert_eq!(release_repo("https://Git.Example.org/o/r.git").as_deref(), Some("git.example.org/o/r"));
        for bad in ["http://git.example.org/o/r", "https://git.example.org/o", "https://user@git.example.org/o/r", "https://git.example.org:1/o/r", "https://localhost/o/r", "https://git.example.org/../r"] {
            assert!(release_repo(bad).is_none(), "{bad}");
        }
        assert_eq!(site("o/r"), ("github.com", "o/r"));
        assert_eq!(site("git.example.org/o/r"), ("git.example.org", "o/r"));
    }

    #[test]
    fn reads_a_checksum_list() {
        let a = |n: &str, h: Option<&str>| Asset { name: n.into(), url: String::new(), size: 0, sha256: h.map(str::to_string) };
        let mut v = [a("a.zip", None), a("b.zip", Some("kept")), a("c.zip", None)];
        let (x, y) = ("AB".repeat(32), "cd".repeat(32));
        apply_sums(&mut v, &format!("{x}  a.zip\r\n{y} *b.zip\nshort  c.zip\n{y}  other-c.zip\n"));
        assert_eq!(v[0].sha256, Some("ab".repeat(32)));
        assert_eq!((v[1].sha256.as_deref(), v[2].sha256.as_deref()), (Some("kept"), None));
    }

    #[test]
    fn reads_a_release() {
        let v = serde_json::json!({"tag_name":"v1","html_url":"p","assets":[
            {"name":"a.zip","browser_download_url":"https://github.com/o/r/a.zip","size":3,"digest":"sha256:AB"},
            {"name":"evil","browser_download_url":"http://x/y","size":1}]});
        let r = parse_release(&v, "github.com").unwrap();
        assert_eq!((r.assets.len(), r.assets[0].sha256.as_deref()), (1, Some("ab")));
        assert!(parse_release(&serde_json::json!({"message":"Not Found"}), "github.com").is_none());
    }

    #[test]
    fn uses_what_is_already_downloaded() {
        let d = std::env::temp_dir().join(format!("mist-dl-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        // The address can't be reached: only the files on disk can make this work.
        let a = Asset { name: "a.zip".into(), url: "https://invalid.invalid/a.zip".into(), size: 3, sha256: Some(abc.into()) };
        let (to, part) = (d.join("a.zip"), d.join(format!("a.zip.{}.part", &abc[..12])));
        fs::write(&to, "abc").unwrap();
        download(&a, &to, &|_| ()).unwrap();
        // An older version's file is replaced by the finished part.
        fs::write(&to, "old").unwrap();
        fs::write(&part, "abc").unwrap();
        download(&a, &to, &|_| ()).unwrap();
        assert_eq!((fs::read_to_string(&to).unwrap().as_str(), part.exists()), ("abc", false));
        // A wrong one is deleted.
        fs::remove_file(&to).unwrap();
        fs::write(&part, "abd").unwrap();
        assert!(download(&a, &to, &|_| ()).unwrap_err().contains("mismatch"));
        assert!(!part.exists() && !to.exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn hashes_a_file() {
        let p = std::env::temp_dir().join(format!("mist-sha-{}", std::process::id()));
        fs::write(&p, "abc").unwrap();
        assert_eq!(sha256(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = fs::remove_file(p);
    }
}
