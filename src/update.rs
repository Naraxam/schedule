//! Keeps the app up to date from its GitHub releases.
//!
//! A release counts when its tag is a higher version than this build (such as
//! `v0.3.0`) and it has `employee-scheduler.exe` attached. The new file is put
//! in place of the running one, and takes over the next time the app starts.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/Naraxam/schedule/releases/latest";
const DOWNLOADS: &str = "https://github.com/Naraxam/schedule/releases/download/";
pub const RELEASES_PAGE: &str = "https://github.com/Naraxam/schedule/releases/latest";
const ASSET: &str = "employee-scheduler.exe";
const MAX_SIZE: u64 = 200 * 1024 * 1024;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub enum Outcome {
    Current,
    /// In place; the next start runs it.
    Installed(Version),
    /// Couldn't find out, most likely because the PC is offline.
    Unknown(String),
    /// There is a new version, but it couldn't be installed.
    Failed(Version, String),
}

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: Version,
    url: String,
    size: u64,
    sha256: String,
}

/// Checks for a newer release and installs it. Slow, so not for the UI thread.
pub fn run() -> Outcome {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return Outcome::Unknown(e.to_string()),
    };
    // Taken on the first check, while the file is still the one that's running.
    static RUNNING: OnceLock<Option<String>> = OnceLock::new();
    let running = RUNNING.get_or_init(|| hash_file(&exe).ok());

    let latest = match fetch_latest() {
        Ok(v) => v,
        Err(e) => return Outcome::Unknown(e),
    };
    remove_old(&exe);
    let current = Version::parse(VERSION).expect("Cargo checks this");
    let release = match newer(&latest, &current) {
        Ok(Some(r)) => r,
        Ok(None) => return Outcome::Current,
        Err((version, e)) => return Outcome::Failed(version, e),
    };
    // Tagged with a higher version than the one it was built with. Installing
    // it again would never end.
    if running.as_ref() == Some(&release.sha256) {
        return Outcome::Current;
    }
    match fetch_and_install(&release, &exe) {
        Ok(()) => Outcome::Installed(release.version),
        Err(e) => Outcome::Failed(release.version, e),
    }
}

fn agent(timeout: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .user_agent("employee-scheduler")
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build()
        .into()
}

/// `Null` when nothing has been released.
fn fetch_latest() -> Result<Value, String> {
    match agent(30).get(LATEST).call() {
        Ok(mut res) => res.body_mut().read_json().map_err(|e| e.to_string()),
        Err(ureq::Error::StatusCode(404)) => Ok(Value::Null),
        Err(e) => Err(e.to_string()),
    }
}

/// The release, if it's newer than `current`. Tags that aren't versions are ignored.
fn newer(latest: &Value, current: &Version) -> Result<Option<Release>, (Version, String)> {
    let tag = latest["tag_name"].as_str().unwrap_or_default();
    let Ok(version) = Version::parse(tag.trim_start_matches(['v', 'V'])) else { return Ok(None) };
    if version <= *current {
        return Ok(None);
    }
    let asset = latest["assets"].as_array().into_iter().flatten().find(|a| a["name"] == ASSET);
    let Some(asset) = asset else {
        return Err((version, format!("The release has no {ASSET} attached.")));
    };
    let url = asset["browser_download_url"].as_str().unwrap_or_default();
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"));
    match (sha256, asset["size"].as_u64()) {
        (Some(sha256), Some(size)) if url.starts_with(DOWNLOADS) && size <= MAX_SIZE => {
            Ok(Some(Release { version, url: url.into(), size, sha256: sha256.to_lowercase() }))
        }
        _ => Err((version, "GitHub's details for the download are incomplete.".into())),
    }
}

fn fetch_and_install(release: &Release, exe: &Path) -> Result<(), String> {
    // Another window of the app may have installed it already.
    if hash_file(exe).is_ok_and(|h| h == release.sha256) {
        return Ok(());
    }
    let bytes = agent(15 * 60)
        .get(&release.url)
        .call()
        .and_then(|mut res| res.body_mut().with_config().limit(MAX_SIZE + 1).read_to_vec())
        .map_err(|e| format!("The download failed: {e}"))?;
    if bytes.len() as u64 != release.size || hash(&bytes) != release.sha256 || !bytes.starts_with(b"MZ") {
        return Err("The download was damaged.".into());
    }
    install(exe, &bytes).map_err(|e| format!("Couldn't replace {}: {e}", exe.display()))
}

/// Windows won't overwrite a running program, but does let it be renamed.
fn install(exe: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = exe.with_extension("new");
    let old = exe.with_extension(format!("{VERSION}.old"));
    let swap = || {
        std::fs::write(&new, bytes)?;
        std::fs::rename(exe, &old)?;
        std::fs::rename(&new, exe).inspect_err(|_| {
            let _ = std::fs::rename(&old, exe);
        })
    };
    swap().inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// Clears out versions replaced earlier. One that's still running stays until next time.
fn remove_old(exe: &Path) {
    let (Some(dir), Some(stem)) = (exe.parent(), exe.file_stem().and_then(|s| s.to_str())) else { return };
    let prefix = format!("{stem}.");
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let version = name.to_str().and_then(|n| n.strip_prefix(&prefix)?.strip_suffix(".old"));
        if version.is_some_and(|v| Version::parse(v).is_ok()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Starts the installed version. The caller then closes this one.
pub fn relaunch() -> io::Result<()> {
    let exe: PathBuf = std::env::current_exe()?;
    std::process::Command::new(exe).spawn().map(|_| ())
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_file(path: &Path) -> io::Result<String> {
    std::fs::read(path).map(|b| hash(&b))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn latest(tag: &str) -> Value {
        json!({"tag_name": tag, "assets": [
            {"name": "notes.txt"},
            {"name": ASSET, "size": 5, "digest": "sha256:AB",
             "browser_download_url": format!("{DOWNLOADS}{tag}/{ASSET}")}
        ]})
    }

    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scheduler-update-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn only_higher_versions_count() {
        let current = Version::new(0, 9, 0);
        for tag in ["initial", "v0.9.0", "v0.8.9", "v0.9.0-beta", ""] {
            assert_eq!(newer(&latest(tag), &current), Ok(None), "{tag}");
        }
        assert_eq!(newer(&Value::Null, &current), Ok(None));
        for tag in ["v0.10.0", "0.10.0"] {
            let r = newer(&latest(tag), &current).unwrap().unwrap();
            assert_eq!((r.version, r.sha256.as_str()), (Version::new(0, 10, 0), "ab"));
        }
    }

    #[test]
    fn unusable_releases_are_refused() {
        let current = Version::new(0, 1, 0);
        for (field, value) in [
            ("name", json!("other.exe")),
            ("digest", Value::Null),
            ("size", json!(MAX_SIZE + 1)),
            ("browser_download_url", json!("https://evil.example/employee-scheduler.exe")),
        ] {
            let mut v = latest("v1.0.0");
            v["assets"][1][field] = value;
            assert!(newer(&v, &current).is_err(), "{field}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn replaces_a_running_program() {
        let dir = folder();
        let exe = dir.join("my scheduler.exe");
        let system = std::env::var("SystemRoot").unwrap();
        std::fs::copy(format!("{system}\\System32\\ping.exe"), &exe).unwrap();
        let mut running = std::process::Command::new(&exe)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        install(&exe, b"new version").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new version");
        assert!(running.try_wait().unwrap().is_none(), "still running");
        remove_old(&exe); // in use, so it stays
        running.kill().unwrap();
        running.wait().unwrap();
        std::fs::write(dir.join("my scheduler.notes.old"), "theirs").unwrap();
        remove_old(&exe);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["my scheduler.exe", "my scheduler.notes.old"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Needs the internet: `cargo test -- --ignored`. Downloads the real latest
    /// release as if it were newer.
    #[test]
    #[ignore]
    fn downloads_from_github() {
        let mut latest = fetch_latest().unwrap();
        latest["tag_name"] = json!("v999.0.0");
        let release = newer(&latest, &Version::new(0, 1, 0)).unwrap().unwrap();
        let dir = folder();
        let exe = dir.join(ASSET);
        std::fs::write(&exe, "old").unwrap();
        let damaged = Release { sha256: "00".into(), ..release.clone() };
        assert!(fetch_and_install(&damaged, &exe).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old", "a bad download changes nothing");
        fetch_and_install(&release, &exe).unwrap();
        assert_eq!(hash_file(&exe).unwrap(), release.sha256);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
