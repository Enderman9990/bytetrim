//! Format conversion: whatever the installed FFmpeg can read, into whatever it
//! can write. Nothing extra is bundled, so the app stays the same size.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::ffmpeg::{self, Tools};
use crate::probe;
use crate::video::Progress;

/// What a common target is, and the encoders it needs.
struct Preset {
    ext: &'static str,
    group: &'static str,
    video: Option<&'static str>,
    audio: Option<&'static str>,
}

const fn preset(
    ext: &'static str,
    group: &'static str,
    video: Option<&'static str>,
    audio: Option<&'static str>,
) -> Preset {
    Preset {
        ext,
        group,
        video,
        audio,
    }
}

const PRESETS: &[Preset] = &[
    preset("mp4", "Video", Some("libx264"), Some("aac")),
    preset("mkv", "Video", Some("libx264"), Some("aac")),
    preset("mov", "Video", Some("libx264"), Some("aac")),
    preset("webm", "Video", Some("libvpx-vp9"), Some("libopus")),
    preset("avi", "Video", Some("mpeg4"), Some("libmp3lame")),
    preset("wmv", "Video", Some("wmv2"), Some("wmav2")),
    preset("flv", "Video", Some("libx264"), Some("aac")),
    preset("ts", "Video", Some("libx264"), Some("aac")),
    preset("m4v", "Video", Some("libx264"), Some("aac")),
    preset("mpg", "Video", Some("mpeg2video"), Some("mp2")),
    preset("ogv", "Video", Some("libtheora"), Some("libvorbis")),
    preset("3gp", "Video", Some("libx264"), Some("aac")),
    preset("mp3", "Audio", None, Some("libmp3lame")),
    preset("m4a", "Audio", None, Some("aac")),
    preset("aac", "Audio", None, Some("aac")),
    preset("wav", "Audio", None, Some("pcm_s16le")),
    preset("flac", "Audio", None, Some("flac")),
    preset("ogg", "Audio", None, Some("libvorbis")),
    preset("opus", "Audio", None, Some("libopus")),
    preset("wma", "Audio", None, Some("wmav2")),
    preset("aiff", "Audio", None, Some("pcm_s16be")),
    preset("ac3", "Audio", None, Some("ac3")),
    preset("mp2", "Audio", None, Some("mp2")),
    preset("png", "Image", Some("png"), None),
    preset("jpg", "Image", Some("mjpeg"), None),
    preset("webp", "Image", Some("libwebp"), None),
    preset("bmp", "Image", Some("bmp"), None),
    preset("tiff", "Image", Some("tiff"), None),
    preset("ico", "Image", Some("png"), None),
    preset("gif", "Animation", Some("gif"), None),
];

/// Outputs that are not one local file, so they are left out of "Other".
const UNSUITABLE: &[&str] = &[
    "dash",
    "fifo",
    "fifo_test",
    "hds",
    "hls",
    "image2",
    "image2pipe",
    "null",
    "rtp",
    "rtp_mpegts",
    "rtsp",
    "sap",
    "segment",
    "stream_segment,ssegment",
    "smoothstreaming",
    "tee",
    "webm_chunk",
    "webm_dash_manifest",
    "whip",
];

#[derive(Serialize)]
pub struct Target {
    pub id: String,
    pub label: String,
    pub group: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub targets: Vec<Target>,
    pub video_encoders: Vec<String>,
    pub audio_encoders: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertOptions {
    /// An extension from the common list, or `f:<muxer>` for any other format.
    pub target: String,
    /// Empty picks a sensible one; "copy" keeps the stream as it is.
    pub video_codec: String,
    pub audio_codec: String,
    /// "high", "balanced" or "small".
    pub quality: String,
    pub output_dir: Option<String>,
}

/// Names from `-encoders`, split into (video, audio).
pub fn parse_encoders(list: &str) -> (Vec<String>, Vec<String>) {
    let (mut video, mut audio) = (Vec::new(), Vec::new());
    for line in list.lines() {
        let mut words = line.split_whitespace();
        let (Some(flags), Some(name)) = (words.next(), words.next()) else {
            continue;
        };
        if flags.len() != 6 || name == "=" {
            continue;
        }
        match flags.chars().next() {
            Some('V') => video.push(name.to_string()),
            Some('A') => audio.push(name.to_string()),
            _ => {}
        }
    }
    (video, audio)
}

/// (name, description) of every muxer that writes a file.
pub fn parse_muxers(list: &str) -> Vec<(String, String)> {
    list.lines()
        .skip_while(|l| !l.trim_start().starts_with("--"))
        .skip(1)
        .filter_map(|line| {
            let (flags, rest) = (line.get(..4)?, line.get(4..)?);
            // "d" marks capture and playback devices, not files.
            if !flags.contains('E') || flags.contains('d') {
                return None;
            }
            let (name, description) = rest.trim().split_once(char::is_whitespace)?;
            (!UNSUITABLE.contains(&name))
                .then(|| (name.to_string(), description.trim().to_string()))
        })
        .collect()
}

pub async fn capabilities(tools: &Tools) -> Result<Capabilities, String> {
    let encoders = ffmpeg::output(&tools.ffmpeg, &["-hide_banner", "-encoders"]).await?;
    let muxers = ffmpeg::output(&tools.ffmpeg, &["-hide_banner", "-muxers"]).await?;
    let (video_encoders, audio_encoders) = parse_encoders(&encoders);
    let has =
        |list: &[String], name: Option<&str>| name.is_none_or(|n| list.iter().any(|e| e == n));
    let mut targets: Vec<Target> = PRESETS
        .iter()
        .filter(|p| has(&video_encoders, p.video) && has(&audio_encoders, p.audio))
        .map(|p| Target {
            id: p.ext.to_string(),
            label: p.ext.to_ascii_uppercase(),
            group: p.group,
        })
        .collect();
    targets.extend(
        parse_muxers(&muxers)
            .into_iter()
            .map(|(name, about)| Target {
                id: format!("f:{name}"),
                label: format!("{name} ({about})"),
                group: "Other",
            }),
    );
    Ok(Capabilities {
        targets,
        video_encoders,
        audio_encoders,
    })
}

/// The extension FFmpeg itself suggests for a muxer.
async fn extension_of(tools: &Tools, muxer: &str) -> Result<String, String> {
    let help = ffmpeg::output(
        &tools.ffmpeg,
        &["-hide_banner", "-h", &format!("muxer={muxer}")],
    )
    .await?;
    let listed = help
        .lines()
        .find_map(|l| l.trim().strip_prefix("Common extensions:"))
        .and_then(|l| l.trim().trim_end_matches('.').split(',').next());
    let name = listed.unwrap_or(muxer);
    Ok(name.chars().filter(char::is_ascii_alphanumeric).collect())
}

/// An empty `<stem>_converted[_n].<ext>`, never an existing file.
fn reserve(input: &Path, dir: Option<&str>, ext: &str) -> Result<PathBuf, String> {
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
        let path = dir.join(format!("{stem}_converted{suffix}.{ext}"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot write to {}: {e}", dir.display())),
        }
    }
    Err("Too many existing _converted files".into())
}

/// Constant-quality flags for the encoders that have them.
fn quality_args(video: Option<&str>, audio: Option<&str>, quality: &str) -> Vec<&'static str> {
    let pick = |high, balanced, small| match quality {
        "high" => high,
        "small" => small,
        _ => balanced,
    };
    let mut args = Vec::new();
    match video {
        Some("libx264" | "libx265") => args.extend(["-crf", pick("18", "23", "28")]),
        Some("libvpx-vp9") => args.extend(["-crf", pick("24", "32", "40"), "-b:v", "0"]),
        Some("libsvtav1") => args.extend(["-crf", pick("24", "32", "42")]),
        Some("mpeg4" | "mpeg2video" | "wmv2" | "mjpeg") => {
            args.extend(["-q:v", pick("2", "5", "10")])
        }
        Some("libtheora") => args.extend(["-q:v", pick("8", "6", "4")]),
        Some("libwebp") => args.extend(["-quality", pick("92", "80", "60")]),
        _ => {}
    }
    match audio {
        Some("aac" | "libmp3lame" | "libvorbis" | "wmav2" | "ac3" | "mp2") => {
            args.extend(["-b:a", pick("256k", "160k", "96k")])
        }
        Some("libopus") => args.extend(["-b:a", pick("192k", "128k", "64k")]),
        _ => {}
    }
    args
}

pub async fn convert(
    tools: &Tools,
    input: &Path,
    opts: &ConvertOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<PathBuf, String> {
    let media = probe::probe(tools, input).await?;
    let (ext, muxer, preset) = match opts.target.strip_prefix("f:") {
        Some(muxer) => (extension_of(tools, muxer).await?, Some(muxer), None),
        None => {
            let preset = PRESETS
                .iter()
                .find(|p| p.ext == opts.target)
                .ok_or("Unknown format")?;
            (preset.ext.to_string(), None, Some(preset))
        }
    };
    let group = preset.map_or("Other", |p| p.group);
    if group == "Audio" && !media.has_audio {
        return Err("This file has no sound to convert".into());
    }
    if matches!(group, "Image" | "Animation") && media.video.is_none() {
        return Err("This file has no picture to convert".into());
    }

    let chosen = |custom: &str, fallback: Option<&'static str>| match custom {
        "" => fallback.map(str::to_string),
        name => Some(name.to_string()),
    };
    let video = chosen(&opts.video_codec, preset.and_then(|p| p.video));
    let audio = chosen(&opts.audio_codec, preset.and_then(|p| p.audio));

    let input_arg = input.to_str().ok_or("The file path is not valid Unicode")?;
    let mut a: Vec<String> = ["-y", "-i", input_arg].map(String::from).into();
    let mut add = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    match group {
        "Audio" => add(&["-map", "0:a:0", "-vn"]),
        "Image" => add(&["-map", "0:v:0", "-frames:v", "1", "-an"]),
        "Animation" => add(&[
            "-an",
            "-vf",
            "fps=15,scale='min(640,iw)':-2:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse",
        ]),
        "Video" => add(&["-map", "0:V:0?", "-map", "0:a:0?"]),
        // Any other format: let FFmpeg choose the streams it can hold.
        _ => {}
    }
    if group == "Video" || group == "Other" {
        if let Some(codec) = &video {
            add(&["-c:v", codec]);
        }
    } else if group == "Image" {
        // The image muxer infers most codecs; WebP needs telling.
        if ext == "webp" {
            add(&["-c:v", "libwebp"]);
        }
    }
    if group == "Video" || group == "Audio" || group == "Other" {
        if let Some(codec) = &audio {
            add(&["-c:a", codec]);
        }
    }
    add(&quality_args(
        video.as_deref(),
        audio.as_deref(),
        &opts.quality,
    ));
    // These players and containers need even sides and the common pixel format.
    if group == "Video" && video.as_deref().is_some_and(|v| v != "copy") {
        add(&["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p"]);
    }
    if ext == "ico" {
        add(&["-vf", "scale='min(256,iw)':-2"]);
    }
    if group == "Image" {
        add(&["-update", "1"]);
    }
    if ext == "m4v" {
        add(&["-f", "mp4"]);
    }
    if let Some(muxer) = muxer {
        add(&["-f", muxer.split(',').next().unwrap_or(muxer)]);
    }

    let output = reserve(input, opts.output_dir.as_deref(), &ext)?;
    a.push(
        output
            .to_str()
            .ok_or("The output path is not valid Unicode")?
            .to_string(),
    );
    let duration = media.duration.unwrap_or(0.0);
    let result = ffmpeg::run(&tools.ffmpeg, &a, None, cancel, |t| {
        if duration > 0.0 {
            progress((t / duration * 100.0).min(99.0), "Converting");
        }
    })
    .await;
    if let Err(e) = result {
        let _ = fs::remove_file(&output);
        return Err(e);
    }
    Ok(output)
}
