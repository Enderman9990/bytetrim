//! Locating ffmpeg/ffprobe and running them with progress and cancellation.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

pub const CANCELLED: &str = "Cancelled";

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegStatus {
    pub found: bool,
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    pub version: Option<String>,
    pub error: Option<String>,
}

/// A `Command` that never flashes a console window on Windows.
pub fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

fn exe_name(tool: &str) -> String {
    format!("{tool}{}", std::env::consts::EXE_SUFFIX)
}

/// Where the app downloads its own copies of the tools.
pub static MANAGED_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .collect()
        })
        .unwrap_or_default();

    dirs.extend(MANAGED_DIR.get().cloned());

    // Next to the app, so a portable build can ship its own binaries.
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }

    // GUI apps often start with a minimal PATH (notably on macOS).
    if cfg!(target_os = "macos") {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from));
    } else if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let winget = PathBuf::from(local).join(r"Microsoft\WinGet");
            dirs.push(winget.join("Links"));
            dirs.extend(winget_packages(&winget.join("Packages")));
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            dirs.push(PathBuf::from(home).join(r"scoop\shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
    } else {
        dirs.extend(["/usr/bin", "/usr/local/bin", "/snap/bin"].map(PathBuf::from));
    }
    dirs
}

/// `bin` folders of ffmpeg packages installed by winget. Without symlink rights
/// winget only edits PATH, which already-running processes do not see.
fn winget_packages(root: &Path) -> Vec<PathBuf> {
    let children = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    children(root)
        .into_iter()
        .filter(|p| p.to_string_lossy().to_ascii_lowercase().contains("ffmpeg"))
        .flat_map(|package| children(&package))
        .map(|build| build.join("bin"))
        .collect()
}

pub fn find(tool: &str) -> Option<PathBuf> {
    let name = exe_name(tool);
    search_dirs()
        .into_iter()
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

/// Resolve both binaries. A custom path is authoritative: if it is wrong we
/// report it instead of silently falling back to another install.
pub fn resolve(custom: Option<&str>) -> Result<Tools, String> {
    let custom = custom.map(str::trim).filter(|s| !s.is_empty());
    let ffmpeg = match custom {
        Some(path) => {
            let path = PathBuf::from(path);
            let named_ffmpeg = path
                .file_stem()
                .is_some_and(|s| s.to_string_lossy().to_lowercase().starts_with("ffmpeg"));
            if !path.is_file() || !named_ffmpeg {
                return Err("The custom path does not point to an ffmpeg binary".into());
            }
            path
        }
        None => find("ffmpeg").ok_or("ffmpeg was not found. Install it or set its path.")?,
    };

    let sibling = ffmpeg.with_file_name(exe_name("ffprobe"));
    let ffprobe = if sibling.is_file() {
        sibling
    } else {
        find("ffprobe").ok_or("ffprobe was not found next to ffmpeg or in PATH")?
    };
    Ok(Tools { ffmpeg, ffprobe })
}

/// Run a short command and return its stdout.
pub async fn output(program: &Path, args: &[&str]) -> Result<String, String> {
    let out = command(program)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Could not start {}: {e}", program.display()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub async fn status(custom: Option<&str>) -> FfmpegStatus {
    let failed = |error: String| FfmpegStatus {
        found: false,
        ffmpeg: None,
        ffprobe: None,
        version: None,
        error: Some(error),
    };
    let tools = match resolve(custom) {
        Ok(t) => t,
        Err(e) => return failed(e),
    };
    match output(&tools.ffmpeg, &["-hide_banner", "-version"]).await {
        Ok(text) => FfmpegStatus {
            found: true,
            version: text.split_whitespace().nth(2).map(str::to_string),
            ffmpeg: Some(tools.ffmpeg.display().to_string()),
            ffprobe: Some(tools.ffprobe.display().to_string()),
            error: None,
        },
        Err(e) => failed(e),
    }
}

/// Run ffmpeg, reporting encoded position (seconds) from `-progress pipe:1`.
pub async fn run(
    ffmpeg: &Path,
    args: &[String],
    cwd: Option<&Path>,
    cancel: &CancellationToken,
    mut on_time: impl FnMut(f64),
) -> Result<(), String> {
    if cancel.is_cancelled() {
        return Err(CANCELLED.into());
    }
    let mut cmd = command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-nostats"])
        .args(["-progress", "pipe:1"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start ffmpeg: {e}"))?;

    // Drain stderr concurrently so a chatty encoder can never fill the pipe.
    let stderr = child.stderr.take().expect("piped stderr");
    let errors = tokio::spawn(async move {
        let mut tail = VecDeque::new();
        let mut reader = BufReader::new(stderr);
        let mut line = Vec::new();
        while matches!(reader.read_until(b'\n', &mut line).await, Ok(n) if n > 0) {
            tail.push_back(String::from_utf8_lossy(&line).trim().to_string());
            if tail.len() > 6 {
                tail.pop_front();
            }
            line.clear();
        }
        Vec::from(tail).join("\n")
    });

    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                return Err(CANCELLED.into());
            }
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    // `out_time_us` is in microseconds.
                    if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<i64>().ok()) {
                        on_time(us.max(0) as f64 / 1_000_000.0);
                    }
                }
                _ => break,
            }
        }
    }

    let exit = child.wait().await.map_err(|e| e.to_string())?;
    let tail = errors.await.unwrap_or_default();
    if exit.success() {
        Ok(())
    } else if tail.is_empty() {
        Err(format!("ffmpeg failed ({exit})"))
    } else {
        Err(tail)
    }
}
