//! A few seconds of a video, encoded as the whole file would be, next to the
//! same seconds of the original.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::ffmpeg::{self, Tools};
use crate::job;
use crate::options::{Mode, TrimOptions};
use crate::probe::{self, Kind};
use crate::video::{self, Progress};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: u64,
    pub mime: &'static str,
    pub start: f64,
    pub length: f64,
    pub total: f64,
    pub estimated_size_label: String,
    pub format: String,
    pub note: Option<String>,
}

/// What the app's web view can play: Linux ones often lack H.264.
const PLAYABLE: (&str, &str) = if cfg!(target_os = "linux") {
    ("webm", "video/webm")
} else {
    ("mp4", "video/mp4")
};

fn root() -> PathBuf {
    std::env::temp_dir().join(format!("bytetrim-preview-{}", std::process::id()))
}

/// An empty folder for a preview, clearing earlier ones.
pub fn scratch() -> Result<PathBuf, String> {
    clear();
    let dir = root().join("image");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Delete every preview file.
pub fn clear() {
    let _ = fs::remove_dir_all(root());
}

/// The playable file for `which`, "before" or "after".
pub fn file(id: u64, which: &str) -> Result<PathBuf, String> {
    if which != "before" && which != "after" {
        return Err("Unknown preview".into());
    }
    Ok(root()
        .join(id.to_string())
        .join(format!("{which}.{}", PLAYABLE.0)))
}

fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| "The file path is not valid Unicode".into())
}

/// Re-wrap for playback at high quality, so what you see is the sample itself.
async fn playable(
    tools: &Tools,
    input: &Path,
    seek: Option<(f64, f64)>,
    output: &Path,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let mut a: Vec<String> = vec!["-y".into()];
    if let Some((start, length)) = seek {
        a.extend(["-ss".into(), format!("{start:.3}")]);
        a.extend(["-t".into(), format!("{length:.3}")]);
    }
    a.extend(["-i".into(), text(input)?.into()]);
    let codec: &[&str] = if PLAYABLE.0 == "webm" {
        &[
            "-c:v",
            "libvpx",
            "-b:v",
            "16M",
            "-crf",
            "8",
            "-deadline",
            "realtime",
            "-cpu-used",
            "4",
            "-c:a",
            "libopus",
        ]
    } else {
        &[
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "16",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ]
    };
    let common = [
        "-map",
        "0:v:0",
        "-map",
        "0:a:0?",
        "-vf",
        "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
    ];
    a.extend(common.iter().chain(codec).map(|s| s.to_string()));
    a.push(text(output)?.into());
    ffmpeg::run(&tools.ffmpeg, &a, None, cancel, |_| {}).await
}

pub async fn make(
    tools: &Tools,
    input: &Path,
    opts: &TrimOptions,
    at: Option<f64>,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<Preview, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    if opts.mode == Mode::Strip {
        return Err("Strip only does not re-encode, so the video looks the same".into());
    }
    clear();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = root().join(id.to_string());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let size = fs::metadata(input).map_err(|e| e.to_string())?.len();
    let kept = job::already_fits(Kind::Video, opts, size);
    let mut opts = opts.clone();
    opts.output_dir = Some(text(&dir)?.to_string());

    let (start, length, total, encoded, note) = if kept {
        let media = probe::probe(tools, input).await?;
        let total = media
            .duration
            .ok_or("Cannot read the duration, so there is no preview")?;
        let length = total.min(video::SAMPLE_SECONDS);
        let last = total - length;
        let start = at.map_or(last / 2.0, |a| a.clamp(0.0, last));
        let note = Some("Already under the target: kept original quality".to_string());
        (start, length, total, None, note)
    } else {
        let scaled = |p: f64, stage: &str| progress(p * 0.7, stage);
        let s = video::sample(tools, input, &opts, at, cancel, &scaled).await?;
        (s.start, s.length, s.total, Some(s.path), s.note)
    };

    progress(70.0, "Preparing playback");
    let seek = Some((start, length));
    playable(tools, input, seek, &file(id, "before")?, cancel).await?;
    progress(85.0, "Preparing playback");
    let after = file(id, "after")?;
    match &encoded {
        Some(sample) => playable(tools, sample, None, &after, cancel).await?,
        None => playable(tools, input, seek, &after, cancel).await?,
    }

    let (estimate, format) = match &encoded {
        Some(sample) => {
            let bytes = fs::metadata(sample).map_err(|e| e.to_string())?.len();
            let mut estimate = (bytes as f64 * total / length) as u64;
            if opts.mode == Mode::Target {
                estimate = estimate.min(video::target_bytes(opts.target_mb)?);
            }
            (estimate, sample.extension())
        }
        None => (size, input.extension()),
    };
    Ok(Preview {
        id,
        mime: PLAYABLE.1,
        start,
        length,
        total,
        estimated_size_label: probe::format_size(estimate),
        format: format
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_uppercase(),
        note,
    })
}
