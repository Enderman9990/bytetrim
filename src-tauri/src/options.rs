//! Settings sent from the UI, and safe output-path handling.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Target,
    Crf,
    /// Remove metadata only; nothing is recompressed.
    Strip,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encoder {
    Auto,
    H264,
    H264Gpu,
    H265,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Fast,
    Balanced,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    Auto,
    Mp3,
    Opus,
    Aac,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    Keep,
    Mp4,
    Webm,
    Mkv,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    Keep,
    Webp,
    Jpeg,
    Png,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimOptions {
    pub mode: Mode,
    pub target_mb: f64,
    pub crf: u8,
    pub encoder: Encoder,
    pub speed: Speed,
    /// Cap on the shorter side, e.g. 1080. `None` keeps the source size and
    /// `Some(0)` picks one that stays sharp at the target bitrate.
    pub resolution: Option<u32>,
    pub fps: Option<u32>,
    /// kbit/s; `None` removes the audio track.
    pub audio_bitrate: Option<u32>,
    pub audio_format: AudioFormat,
    pub container: Container,
    pub image_format: ImageFormat,
    pub image_quality: u8,
    /// JPEG quality for images inside PDFs.
    pub pdf_quality: u8,
    /// Downsample PDF images drawn above this resolution. `None` keeps them.
    pub pdf_dpi: Option<u32>,
    pub pdf_grayscale: bool,
    pub two_pass: bool,
    pub strip_metadata: bool,
    pub output_dir: Option<String>,
    /// Keep only this part of a video or audio file, in seconds.
    #[serde(default)]
    pub clip_start: Option<f64>,
    #[serde(default)]
    pub clip_end: Option<f64>,
}

/// Create an empty `<stem>_trimmed[_n].<ext>` file and return its path.
/// `create_new` guarantees an existing file is never overwritten.
pub fn reserve_output(input: &Path, dir: Option<&str>, ext: &str) -> Result<PathBuf, String> {
    reserve_named(input, dir, "trimmed", ext)
}

/// The same for `<stem>_<kind>[_n].<ext>`.
pub fn reserve_named(
    input: &Path,
    dir: Option<&str>,
    kind: &str,
    ext: &str,
) -> Result<PathBuf, String> {
    let dir = match dir.filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => input
            .parent()
            .ok_or("The input file has no parent folder")?
            .to_path_buf(),
    };
    let stem = input
        .file_stem()
        .ok_or("The input file has no name")?
        .to_string_lossy();
    for n in 1..1000 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("_{n}")
        };
        let path = dir.join(format!("{stem}_{kind}{suffix}.{ext}"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot write to {}: {e}", dir.display())),
        }
    }
    Err(format!("Too many existing _{kind} files"))
}
