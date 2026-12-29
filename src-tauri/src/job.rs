//! Runs one file through the right compressor, and keeps the promise that a
//! result is never bigger than what went in unless a conversion was asked for.

use std::fs;
use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

use crate::ffmpeg::Tools;
use crate::options::{reserve_output, AudioFormat, Encoder, ImageFormat, Mode, TrimOptions};
use crate::probe::Kind;
use crate::video::{self, Progress};
use crate::{pdf, photo, strip};

const KEPT: &str = "Already small: kept original quality";

/// Whether the settings ask for something a plain copy would not deliver.
fn wants_change(kind: Kind, o: &TrimOptions) -> bool {
    let clipped = o.clip_start.is_some() || o.clip_end.is_some();
    match kind {
        Kind::Video => {
            clipped
                || o.audio_bitrate.is_none()
                || o.fps.is_some()
                || o.resolution.is_some_and(|r| r > 0)
                || o.encoder != Encoder::Auto
        }
        Kind::Audio => clipped || o.audio_format != AudioFormat::Auto,
        Kind::Image => o.image_format != ImageFormat::Keep,
        Kind::Pdf => o.pdf_grayscale || o.pdf_dpi.is_some(),
    }
}

fn extension(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpeg" => "jpg".into(),
        "tif" => "tiff".into(),
        // One MP4 family: keeping a .mov is as good as writing the .mp4.
        "mov" | "m4v" => "mp4".into(),
        _ => ext,
    }
}

async fn compress(
    tools: Result<&Tools, &String>,
    input: &Path,
    kind: Kind,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<(PathBuf, Option<String>), String> {
    match kind {
        Kind::Video | Kind::Audio => {
            let tools = tools.map_err(Clone::clone)?;
            video::process(tools, input, kind, opts, cancel, progress).await
        }
        _ => {
            let (input, opts) = (input.to_path_buf(), opts.clone());
            tauri::async_runtime::spawn_blocking(move || match kind {
                Kind::Pdf => pdf::process(&input, &opts),
                _ if opts.mode == Mode::Strip => strip::image(&input, &opts),
                _ => photo::process(&input, &opts),
            })
            .await
            .map_err(|e| e.to_string())?
        }
    }
}

/// The original, minus metadata if that was asked for, with nothing re-encoded.
async fn untouched(
    tools: Result<&Tools, &String>,
    input: &Path,
    kind: Kind,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<PathBuf, String> {
    if opts.strip_metadata {
        let lossless = TrimOptions {
            mode: Mode::Strip,
            ..opts.clone()
        };
        return Ok(compress(tools, input, kind, &lossless, cancel, progress)
            .await?
            .0);
    }
    let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    let output = reserve_output(input, opts.output_dir.as_deref(), ext)?;
    fs::copy(input, &output).map_err(|e| e.to_string())?;
    Ok(output)
}

/// Whether a file is left as it is because it already meets the target.
pub fn already_fits(kind: Kind, opts: &TrimOptions, size: u64) -> bool {
    opts.mode == Mode::Target
        && !wants_change(kind, opts)
        && matches!(kind, Kind::Video | Kind::Audio)
        && video::target_bytes(opts.target_mb).is_ok_and(|cap| size <= cap)
}

pub async fn run(
    tools: Result<&Tools, &String>,
    input: &Path,
    kind: Kind,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<(PathBuf, Option<String>), String> {
    let size = fs::metadata(input).map_err(|e| e.to_string())?.len();
    let may_keep = opts.mode != Mode::Strip && !wants_change(kind, opts);

    // A video or song that already fits needs no lossy pass at all.
    if already_fits(kind, opts, size) {
        let output = untouched(tools, input, kind, opts, cancel, progress).await?;
        return Ok((output, Some(KEPT.into())));
    }

    let (output, note) = compress(tools, input, kind, opts, cancel, progress).await?;
    let grew = fs::metadata(&output).map_err(|e| e.to_string())?.len() >= size;
    if may_keep && grew && extension(input) == extension(&output) {
        let kept = untouched(tools, input, kind, opts, cancel, progress).await;
        if let Ok(kept) = kept {
            let _ = fs::remove_file(output);
            return Ok((kept, Some(KEPT.into())));
        }
    }
    Ok((output, note))
}
