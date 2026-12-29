//! Quick tools for one video: remove the sound, save the sound, make a GIF,
//! or rotate, crop and resize.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::ffmpeg::{self, Tools};
use crate::options::reserve_named;
use crate::probe;
use crate::video::Progress;

/// A longer GIF is enormous and takes minutes to make.
const MAX_GIF_SECONDS: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Mute,
    Audio,
    Gif,
    Transform,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditOptions {
    pub tool: Tool,
    /// Clockwise degrees: 0, 90, 180 or 270.
    #[serde(default)]
    pub rotate: u16,
    #[serde(default)]
    pub flip: bool,
    /// Percent cut from the left, top, right and bottom, after rotating.
    #[serde(default)]
    pub crop: [f64; 4],
    /// Cap on the shorter side.
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub clip_start: Option<f64>,
    #[serde(default)]
    pub clip_end: Option<f64>,
    pub strip_metadata: bool,
    pub output_dir: Option<String>,
}

/// The `-vf` chain for a transform; refuses one that changes nothing.
pub fn filters(opts: &EditOptions) -> Result<String, String> {
    let mut chain: Vec<String> = Vec::new();
    match opts.rotate {
        0 => {}
        90 => chain.push("transpose=clock".into()),
        180 => chain.push("hflip,vflip".into()),
        270 => chain.push("transpose=cclock".into()),
        _ => return Err("Rotate by 0, 90, 180 or 270 degrees".into()),
    }
    if opts.flip {
        chain.push("hflip".into());
    }
    let [left, top, right, bottom] = opts.crop;
    if opts.crop.iter().any(|c| !(0.0..=90.0).contains(c))
        || left + right > 90.0
        || top + bottom > 90.0
    {
        return Err("Crop less than 90% in each direction".into());
    }
    if opts.crop.iter().any(|&c| c > 0.0) {
        chain.push(format!(
            "crop=iw*{:.4}:ih*{:.4}:iw*{:.4}:ih*{:.4}",
            1.0 - (left + right) / 100.0,
            1.0 - (top + bottom) / 100.0,
            left / 100.0,
            top / 100.0
        ));
    }
    if let Some(size) = opts.size {
        chain.push(format!(
            "scale='if(gt(iw,ih),-2,min(iw,{size}))':'if(gt(iw,ih),min(ih,{size}),-2)'"
        ));
    }
    if chain.is_empty() {
        return Err("Choose a rotation, crop or size first".into());
    }
    // H.264 needs even sides.
    chain.push("scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p".into());
    Ok(chain.join(","))
}

pub async fn process(
    tools: &Tools,
    input: &Path,
    opts: &EditOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<PathBuf, String> {
    let media = probe::probe(tools, input).await?;
    if media.video.is_none() {
        return Err("This file has no picture".into());
    }
    if opts.tool == Tool::Audio && !media.has_audio {
        return Err("This video has no sound".into());
    }
    let total = media.duration.unwrap_or(0.0);
    let start = opts.clip_start.unwrap_or(0.0);
    let end = opts
        .clip_end
        .map_or(total, |e| if total > 0.0 { e.min(total) } else { e });
    let clipped = opts.clip_start.is_some() || opts.clip_end.is_some();
    if clipped && !(start >= 0.0 && end - start >= 0.1) {
        return Err("The clip must end after it starts".into());
    }
    let length = if clipped { end - start } else { total };
    if opts.tool == Tool::Gif && !(length > 0.0 && length <= MAX_GIF_SECONDS) {
        return Err(format!(
            "A GIF can be up to {MAX_GIF_SECONDS} seconds. Cut a shorter part first."
        ));
    }

    let source = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let (suffix, ext) = match opts.tool {
        Tool::Mute => ("muted", source.clone()),
        Tool::Audio => ("audio", "mp3".to_string()),
        Tool::Gif => ("clip", "gif".to_string()),
        Tool::Transform => (
            "edited",
            match source.as_str() {
                "mov" | "mkv" => source.clone(),
                _ => "mp4".to_string(),
            },
        ),
    };
    let chain = match opts.tool {
        Tool::Transform => Some(filters(opts)?),
        _ => None,
    };

    let mut a: Vec<String> = vec!["-y".into()];
    if clipped {
        a.extend([
            "-ss".into(),
            format!("{start:.3}"),
            "-t".into(),
            format!("{length:.3}"),
        ]);
    }
    a.push("-i".into());
    a.push(
        input
            .to_str()
            .ok_or("The file path is not valid Unicode")?
            .into(),
    );
    let mut add = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    match opts.tool {
        Tool::Mute => add(&["-map", "0:V:0", "-c:v", "copy", "-an"]),
        Tool::Audio => add(&["-map", "0:a:0", "-vn", "-c:a", "libmp3lame", "-q:a", "2"]),
        Tool::Gif => add(&[
            "-map",
            "0:V:0",
            "-an",
            "-vf",
            "fps=15,scale='min(480,iw)':-2:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse",
        ]),
        Tool::Transform => {
            add(&["-map", "0:V:0", "-map", "0:a:0?", "-vf"]);
            add(&[chain.as_deref().unwrap_or_default()]);
            add(&["-c:v", "libx264", "-crf", "20", "-preset", "medium"]);
            add(&["-c:a", "aac", "-b:a", "192k"]);
        }
    }
    if opts.strip_metadata {
        add(&[
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-fflags",
            "+bitexact",
        ]);
    }
    if ext == "m4v" {
        add(&["-f", "mp4"]);
    }

    let output = reserve_named(input, opts.output_dir.as_deref(), suffix, &ext)?;
    a.push(
        output
            .to_str()
            .ok_or("The output path is not valid Unicode")?
            .into(),
    );
    let result = ffmpeg::run(&tools.ffmpeg, &a, None, cancel, |t| {
        if length > 0.0 {
            progress((t / length * 100.0).min(99.0), "Working");
        }
    })
    .await;
    if let Err(e) = result {
        let _ = fs::remove_file(&output);
        return Err(e);
    }
    Ok(output)
}
