//! Self-update from GitHub Releases: download, check the SHA-256 GitHub
//! publishes and the publisher's own signature, then swap the program in place.

use std::fs;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};

use crate::install;

/// The public half of the publisher's signing key. The private half stays off
/// GitHub, so taking over the account is not enough to push an update.
const PUBLIC_KEY: &str = include_str!("../update-key.pub");

const LATEST: &str = "https://api.github.com/repos/Enderman9990/bytetrim/releases/latest";

/// What this copy of the app is, which decides how it gets replaced.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A Windows executable or a Linux AppImage.
    File(PathBuf),
    /// A macOS `.app` directory.
    Bundle(PathBuf),
    /// Installed by dpkg; the package manager has to do the writing.
    Deb,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    /// Where the download's signature is, and the name it must have signed.
    pub signature: String,
    pub signed_name: String,
}

/// `v1.2.3` to a comparable tuple.
fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    Some((next()?, next()?, next()?))
}

/// Release assets are named by the workflow in `.github/workflows/release.yml`.
fn wanted(target: &Target, name: &str) -> bool {
    match target {
        Target::Deb => name.ends_with(".deb"),
        Target::Bundle(_) => name == "bytetrim-macos-arm64.app.tar.gz",
        Target::File(_) if cfg!(windows) => name == "bytetrim-windows-x64.exe",
        Target::File(_) => name == "bytetrim-linux-x86_64.AppImage",
    }
}

/// The newer release for this kind of install, if the JSON describes one.
pub fn parse(json: &str, current: &str, target: &Target) -> Result<Option<Release>, String> {
    let release: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().unwrap_or("");
    if version(tag) <= version(current) {
        return Ok(None);
    }
    let asset = release["assets"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|a| a["name"].as_str().is_some_and(|n| wanted(target, n)))
        })
        .ok_or("The new release has no download for this system")?;
    let field = |key: &str| asset[key].as_str().map(str::to_string);
    let name = asset["name"].as_str().unwrap_or("");
    let signature = release["assets"]
        .as_array()
        .and_then(|list| list.iter().find(|a| a["name"] == format!("{name}.sig")))
        .and_then(|a| a["browser_download_url"].as_str())
        .ok_or("The new release is not signed")?
        .to_string();
    let version = tag.trim_start_matches('v').to_string();
    Ok(Some(Release {
        signature,
        signed_name: format!("{version}__{name}"),
        version,
        url: field("browser_download_url").ok_or("Missing download link")?,
        // Never install something we cannot verify.
        sha256: field("digest")
            .and_then(|d| d.strip_prefix("sha256:").map(str::to_string))
            .ok_or("The release has no SHA-256 checksum")?,
    }))
}

pub fn check(current: &str, target: &Target) -> Result<Option<Release>, String> {
    let mut response = match ureq::get(LATEST).header("User-Agent", "ByteTrim").call() {
        Ok(response) => response,
        // No release has been published yet.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(format!("Update check failed: {e}")),
    };
    let json = response
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse(&json, current, target)
}

/// Both `signature` and `key` are in the base64 form `tauri signer` writes.
pub fn verify(data: &[u8], signature: &str, key: &str, name: &str) -> Result<(), String> {
    let text = |encoded: &str| {
        STANDARD
            .decode(encoded.trim())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
    };
    let key = text(key)
        .and_then(|k| PublicKey::decode(&k).ok())
        .ok_or("This build has no update key")?;
    let signature = text(signature)
        .and_then(|s| Signature::decode(&s).ok())
        .ok_or("The update's signature cannot be read")?;
    key.verify(data, &signature, false)
        .map_err(|_| "The update is not signed by the publisher")?;
    // Signed along with the file: an older, genuine build cannot be passed off.
    if !signature
        .trusted_comment()
        .ends_with(&format!("file:{name}"))
    {
        return Err("The signature belongs to a different download".into());
    }
    Ok(())
}

/// Check a downloaded file against the release's signature.
pub fn check_signature(release: &Release, file: &Path) -> Result<(), String> {
    let signature = ureq::get(&release.signature)
        .header("User-Agent", "ByteTrim")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| format!("Could not fetch the signature: {e}"))?;
    let data = fs::read(file).map_err(|e| e.to_string())?;
    verify(&data, &signature, PUBLIC_KEY, &release.signed_name)
}

pub fn current_target() -> Option<Target> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(windows) {
        Some(Target::File(exe))
    } else if cfg!(target_os = "macos") {
        exe.ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map(|p| Target::Bundle(p.to_path_buf()))
    } else if let Some(image) = std::env::var_os("APPIMAGE") {
        Some(Target::File(image.into()))
    } else {
        exe.starts_with("/usr").then_some(Target::Deb)
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn remove(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// A new folder only this user can write to, under an unguessable name. The
/// package waits here to be installed as root, so no one else may swap it.
pub fn private_dir(parent: &Path) -> Result<PathBuf, String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    let name: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let dir = parent.join(format!("bytetrim-update-{name}"));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    // Not recursive: an existing folder is an error, never reused.
    builder.create(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Put `new` where `target` is. A running program can be renamed but not
/// overwritten on Windows, so the old one is moved aside first.
fn swap(new: &Path, target: &Path) -> Result<(), String> {
    let old = sibling(target, ".old");
    remove(&old);
    fs::rename(target, &old).map_err(|e| format!("Cannot replace the app: {e}"))?;
    if let Err(e) = fs::rename(new, target) {
        let _ = fs::rename(&old, target);
        return Err(format!("Cannot replace the app: {e}"));
    }
    // Fails for a running Windows exe; `cleanup` gets it next launch.
    remove(&old);
    Ok(())
}

/// Remove what a previous update left behind.
pub fn cleanup() {
    if let Some(Target::File(path) | Target::Bundle(path)) = current_target() {
        remove(&sibling(&path, ".old"));
        remove(&sibling(&path, ".new"));
    }
}

/// Download, verify and install. Nothing changes unless every step succeeds.
pub fn apply(
    release: &Release,
    target: &Target,
    progress: &dyn Fn(f64),
    trusted: &dyn Fn(&Release, &Path) -> Result<(), String>,
) -> Result<(), String> {
    match target {
        Target::File(path) => {
            let new = sibling(path, ".new");
            install::fetch(&release.url, &release.sha256, &new, progress)?;
            trusted(release, &new).inspect_err(|_| remove(&new))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&new, fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            swap(&new, path).inspect_err(|_| remove(&new))
        }
        Target::Bundle(path) => {
            let staging = sibling(path, ".new");
            remove(&staging);
            fs::create_dir_all(&staging)
                .map_err(|e| format!("Move ByteTrim to Applications to update it: {e}"))?;
            let result = (|| {
                let archive = staging.join("update.tar.gz");
                install::fetch(&release.url, &release.sha256, &archive, progress)?;
                trusted(release, &archive)?;
                let file = fs::File::open(&archive).map_err(|e| e.to_string())?;
                tar::Archive::new(flate2::read::GzDecoder::new(file))
                    .unpack(&staging)
                    .map_err(|e| e.to_string())?;
                let app = fs::read_dir(&staging)
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| p.extension().is_some_and(|e| e == "app"))
                    .ok_or("The update did not contain an app")?;
                swap(&app, path)
            })();
            remove(&staging);
            result
        }
        Target::Deb => {
            let dir = private_dir(&std::env::temp_dir())?;
            let result = (|| {
                let package = dir.join("bytetrim.deb");
                install::fetch(&release.url, &release.sha256, &package, progress)?;
                trusted(release, &package)?;
                // The desktop shows its own password prompt.
                let status = std::process::Command::new("pkexec")
                    .args(["dpkg", "-i"])
                    .arg(&package)
                    .status()
                    .map_err(|e| format!("Could not start the installer: {e}"))?;
                status
                    .success()
                    .then_some(())
                    .ok_or_else(|| "The update was not installed".into())
            })();
            remove(&dir);
            result
        }
    }
}
