//! Fetch ffmpeg and cloudflared after first launch, so the installer stays
//! small. Every download is checked against the publisher's SHA-256.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};
use ureq::ResponseExt;

const RIEDL: &str = "https://ffmpeg.martin-riedl.de/redirect/latest";
const GYAN: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const CLOUDFLARED: &str = "https://api.github.com/repos/cloudflare/cloudflared/releases/latest";

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Ffmpeg,
    Cloudflared,
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut request = ureq::get(url).header("User-Agent", "ByteTrim");
    // CI runners share an address, so anonymous GitHub API calls get throttled.
    if url.starts_with("https://api.github.com/") {
        if let Ok(token) = std::env::var("BYTETRIM_GITHUB_TOKEN") {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
    }
    request.call().map_err(|e| format!("Download failed: {e}"))
}

fn text(url: &str) -> Result<String, String> {
    get(url)?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Download to `dest`, reporting 0-100, and verify the digest.
pub fn fetch(url: &str, sha256: &str, dest: &Path, progress: &dyn Fn(f64)) -> Result<(), String> {
    let mut response = get(url)?;
    let total: f64 = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .unwrap_or(0.0);
    let mut reader = response.body_mut().as_reader();
    let mut file = File::create(dest).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let (mut done, mut shown) = (0.0, -1.0);
    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        done += n as f64;
        let percent = if total > 0.0 {
            (done / total * 100.0).floor()
        } else {
            0.0
        };
        if percent > shown {
            shown = percent;
            progress(percent);
        }
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = fs::remove_file(dest);
        return Err("Download was corrupted (checksum mismatch)".into());
    }
    Ok(())
}

/// Write `source` as an executable, appearing under its final name only once
/// complete.
fn install(source: &mut dyn Read, dir: &Path, name: &str) -> Result<(), String> {
    let part = dir.join(format!("{name}.part"));
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    std::io::copy(source, &mut file).map_err(|e| e.to_string())?;
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    fs::rename(&part, dir.join(name)).map_err(|e| e.to_string())
}

fn unzip(archive: &Path, dir: &Path, names: &[String]) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut found = 0;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        // Only the bare file name is used, so archive paths cannot escape.
        let name = entry.name().map_err(|e| e.to_string())?;
        let base = name.rsplit('/').next().unwrap_or("").to_string();
        drop(name);
        if names.contains(&base) {
            install(&mut entry, dir, &base)?;
            found += 1;
        }
    }
    if found == names.len() {
        Ok(())
    } else {
        Err("The download did not contain the expected programs".into())
    }
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn ffmpeg(dir: &Path, progress: &dyn Fn(f64)) -> Result<String, String> {
    let download: PathBuf = dir.join("ffmpeg.download");
    let checksum = |url: &str| -> Result<String, String> {
        let body = text(&format!("{url}.sha256"))?;
        body.split_whitespace()
            .next()
            .map(str::to_string)
            .ok_or_else(|| "Missing checksum".into())
    };
    let mut fetched = String::new();
    if cfg!(windows) {
        fetched = checksum(GYAN)?;
        fetch(GYAN, &fetched, &download, progress)?;
        unzip(&download, dir, &[exe("ffmpeg"), exe("ffprobe")])?;
    } else {
        // Apple Silicon is only published as snapshot builds.
        let channel = if cfg!(target_os = "macos") {
            "macos/arm64/snapshot"
        } else {
            "linux/amd64/release"
        };
        for (i, name) in ["ffmpeg", "ffprobe"].into_iter().enumerate() {
            // The checksum lives next to the file the redirect points at.
            let url = get(&format!("{RIEDL}/{channel}/{name}.zip"))?
                .get_uri()
                .to_string();
            let sha = checksum(&url)?;
            fetch(&url, &sha, &download, &|p| {
                progress(i as f64 * 50.0 + p / 2.0)
            })?;
            fetched.push_str(&sha);
            unzip(&download, dir, &[exe(name)])?;
        }
    }
    let _ = fs::remove_file(download);
    Ok(fetched)
}

/// The download for this system and its published SHA-256.
fn cloudflared_latest() -> Result<(&'static str, String, String), String> {
    let asset = if cfg!(windows) {
        "cloudflared-windows-amd64.exe"
    } else if cfg!(target_os = "macos") {
        "cloudflared-darwin-arm64.tgz"
    } else {
        "cloudflared-linux-amd64"
    };
    let release: serde_json::Value =
        serde_json::from_str(&text(CLOUDFLARED)?).map_err(|e| e.to_string())?;
    let entry = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == asset))
        .ok_or("cloudflared has no build for this system")?;
    let url = entry["browser_download_url"]
        .as_str()
        .ok_or("Missing download link")?;
    let digest = entry["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("Missing checksum")?;
    Ok((asset, url.to_string(), digest.to_string()))
}

fn cloudflared(dir: &Path, progress: &dyn Fn(f64)) -> Result<String, String> {
    let (asset, url, digest) = cloudflared_latest()?;
    let download = dir.join("cloudflared.download");
    fetch(&url, &digest, &download, progress)?;
    let file = File::open(&download).map_err(|e| e.to_string())?;
    if asset.ends_with(".tgz") {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        let mut entry = tar
            .entries()
            .map_err(|e| e.to_string())?
            .flatten()
            .find(|e| e.path().is_ok_and(|p| p.ends_with("cloudflared")))
            .ok_or("The download did not contain cloudflared")?;
        install(&mut entry, dir, "cloudflared")?;
    } else {
        install(&mut { file }, dir, &exe("cloudflared"))?;
    }
    let _ = fs::remove_file(download);
    Ok(digest)
}

/// How long a downloaded tool is trusted before asking for a newer one.
const CHECK_EVERY: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Holds the checksum of what was downloaded; its age is the last check.
fn marker(tool: Tool, dir: &Path) -> PathBuf {
    dir.join(match tool {
        Tool::Ffmpeg => "ffmpeg.source",
        Tool::Cloudflared => "cloudflared.source",
    })
}

pub fn download(tool: Tool, dir: &Path, progress: &dyn Fn(f64)) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let fetched = match tool {
        Tool::Ffmpeg => ffmpeg(dir, progress)?,
        Tool::Cloudflared => cloudflared(dir, progress)?,
    };
    fs::write(marker(tool, dir), fetched).map_err(|e| e.to_string())
}

/// Whether the app's own copy of a tool is due for a check.
pub fn stale(tool: Tool, dir: &Path, now: SystemTime) -> bool {
    let name = match tool {
        Tool::Ffmpeg => "ffmpeg",
        Tool::Cloudflared => "cloudflared",
    };
    if !dir.join(exe(name)).is_file() {
        return false;
    }
    let checked = fs::metadata(marker(tool, dir)).and_then(|m| m.modified());
    checked.map_or(true, |at| {
        now.duration_since(at).is_ok_and(|age| age >= CHECK_EVERY)
    })
}

/// The checksum the publisher lists today.
fn published(tool: Tool) -> Result<String, String> {
    let checksum = |url: &str| -> Result<String, String> {
        let body = text(&format!("{url}.sha256"))?;
        body.split_whitespace()
            .next()
            .map(str::to_string)
            .ok_or_else(|| "Missing checksum".into())
    };
    match tool {
        Tool::Cloudflared => Ok(cloudflared_latest()?.2),
        Tool::Ffmpeg if cfg!(windows) => checksum(GYAN),
        Tool::Ffmpeg => {
            let channel = if cfg!(target_os = "macos") {
                "macos/arm64/snapshot"
            } else {
                "linux/amd64/release"
            };
            let mut all = String::new();
            for name in ["ffmpeg", "ffprobe"] {
                let url = get(&format!("{RIEDL}/{channel}/{name}.zip"))?;
                all.push_str(&checksum(&url.get_uri().to_string())?);
            }
            Ok(all)
        }
    }
}

/// Replace an outdated copy of a tool the app downloaded earlier. A program that
/// is running cannot be replaced on Windows; the next launch tries again.
pub fn refresh(tool: Tool, dir: &Path) -> Result<(), String> {
    if !stale(tool, dir, SystemTime::now()) {
        return Ok(());
    }
    let latest = published(tool)?;
    let have = fs::read_to_string(marker(tool, dir)).unwrap_or_default();
    if have.eq_ignore_ascii_case(&latest) {
        // Rewriting moves the date of the last check forward.
        return fs::write(marker(tool, dir), have).map_err(|e| e.to_string());
    }
    download(tool, dir, &|_| {})
}
