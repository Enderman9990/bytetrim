//! Video and audio compression through ffmpeg.
//!
//! "Target size" mode derives bitrates from the duration, then verifies the
//! result on disk and re-encodes lower if it overshot. A file over the cap is
//! never reported as success.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tokio_util::sync::CancellationToken;

use crate::ffmpeg::{self, Tools};
use crate::options::{reserve_output, AudioFormat, Container, Encoder, Mode, Speed, TrimOptions};
use crate::probe::{self, Kind, Media};

/// Share of the byte budget given to streams; the rest covers muxing overhead.
const MUX_HEADROOM: f64 = 0.97;
const MIN_VIDEO_KBPS: f64 = 10.0;
const MIN_AUDIO_KBPS: u32 = 16;
const MAX_ATTEMPTS: u32 = 7;
/// Short sides tried, largest first, when the resolution is automatic.
const LADDER: [u32; 6] = [1080, 720, 480, 360, 240, 144];
const MP3_RATES: [u32; 16] = [
    16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];

pub type Progress<'a> = &'a (dyn Fn(f64, &str) + Send + Sync);

macro_rules! args {
    ($($a:expr),* $(,)?) => { vec![$($a.to_string()),*] };
}

pub fn target_bytes(mb: f64) -> Result<u64, String> {
    if !mb.is_finite() || mb <= 0.0 || mb > 100_000.0 {
        return Err("Enter a target size above 0 MB".into());
    }
    Ok((mb * 1_000_000.0).floor() as u64)
}

fn total_kbps(target: u64, duration: f64) -> f64 {
    target as f64 * 8.0 * MUX_HEADROOM / 1000.0 / duration
}

/// Say what would work, not just that this does not.
fn too_small(duration: f64, floor_kbps: f64) -> String {
    let mb = floor_kbps * duration / 8.0 / 1000.0 / MUX_HEADROOM;
    format!(
        "Too small for this length. Use at least {:.1} MB, or cut a shorter clip.",
        (mb * 10.0).ceil() / 10.0
    )
}

/// Split the byte budget into (video, audio) kbit/s. `audio` is the requested
/// bitrate; it is lowered when it would eat more than a quarter of the budget.
pub fn split_budget(target: u64, duration: f64, audio: Option<u32>) -> Result<(u32, u32), String> {
    let total = total_kbps(target, duration);
    let audio = audio.map_or(0, |wanted| {
        wanted.min(((total * 0.25) as u32).max(MIN_AUDIO_KBPS))
    });
    // Before giving up, squeeze the sound to its floor.
    let audio = if total - f64::from(audio) < MIN_VIDEO_KBPS {
        audio.min(MIN_AUDIO_KBPS)
    } else {
        audio
    };
    let video = total - f64::from(audio);
    if video < MIN_VIDEO_KBPS {
        return Err(too_small(duration, MIN_VIDEO_KBPS + f64::from(audio)));
    }
    Ok((video as u32, audio))
}

/// Downscale so the shorter side fits `cap`; both sides are always even.
pub fn scaled_size(width: u32, height: u32, cap: Option<u32>) -> (u32, u32) {
    let short = width.min(height);
    let factor = match cap {
        Some(cap) if short > cap => f64::from(cap) / f64::from(short),
        _ => 1.0,
    };
    let even = |v: u32| (((f64::from(v) * factor / 2.0).round() as u32) * 2).max(2);
    (even(width), even(height))
}

/// Below roughly this many bits per pixel, H.264 turns visibly blocky.
pub const SHARP_BITS_PER_PIXEL: f64 = 0.05;

/// The largest standard size that still looks sharp at `kbps`.
pub fn auto_cap(width: u32, height: u32, fps: f64, kbps: u32) -> Option<u32> {
    let fps = if fps > 0.0 { fps } else { 30.0 };
    let sharp = |cap: Option<u32>| {
        let (w, h) = scaled_size(width, height, cap);
        f64::from(kbps) * 1000.0 / (f64::from(w) * f64::from(h) * fps) >= SHARP_BITS_PER_PIXEL
    };
    std::iter::once(None)
        .chain(LADDER.into_iter().map(Some))
        .find(|&cap| sharp(cap))
        .unwrap_or(Some(LADDER[LADDER.len() - 1]))
}

/// The requested part of a file as (start, length) in seconds.
fn clip(opts: &TrimOptions, duration: Option<f64>) -> Result<Option<(f64, f64)>, String> {
    if opts.clip_start.is_none() && opts.clip_end.is_none() {
        return Ok(None);
    }
    let start = opts.clip_start.unwrap_or(0.0);
    let end = match (opts.clip_end, duration) {
        (Some(end), Some(total)) => end.min(total),
        (Some(end), None) => end,
        (None, Some(total)) => total,
        (None, None) => return Err("Enter where the clip should end".into()),
    };
    if !(start >= 0.0 && end - start >= 0.1) {
        return Err("The clip must end after it starts".into());
    }
    Ok(Some((start, end - start)))
}

/// Input options that seek to the clip; they must precede `-i`.
fn seek_args(range: Option<(f64, f64)>) -> Vec<String> {
    match range {
        Some((start, length)) => args!["-ss", format!("{start:.3}"), "-t", format!("{length:.3}")],
        None => Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Codec {
    X264,
    X265,
    Vp9,
    SvtAv1,
    AomAv1,
    Nvenc,
    Qsv,
    Amf,
    VideoToolbox,
    Vaapi,
}

impl Codec {
    fn name(self) -> &'static str {
        match self {
            Codec::X264 => "libx264",
            Codec::X265 => "libx265",
            Codec::Vp9 => "libvpx-vp9",
            Codec::SvtAv1 => "libsvtav1",
            Codec::AomAv1 => "libaom-av1",
            Codec::Nvenc => "h264_nvenc",
            Codec::Qsv => "h264_qsv",
            Codec::Amf => "h264_amf",
            Codec::VideoToolbox => "h264_videotoolbox",
            Codec::Vaapi => "h264_vaapi",
        }
    }

    fn supports_two_pass(self) -> bool {
        // Not VP9: libvpx's two-pass mode can overshoot several-fold on noisy
        // footage, whereas its single-pass constant bitrate stays predictable.
        matches!(self, Codec::X264 | Codec::X265 | Codec::AomAv1)
    }

    fn preset(self, speed: Speed) -> Vec<String> {
        let pick = |fast: &str, balanced: &str, max: &str| match speed {
            Speed::Fast => fast.to_string(),
            Speed::Balanced => balanced.to_string(),
            Speed::Max => max.to_string(),
        };
        match self {
            Codec::X264 | Codec::X265 | Codec::Qsv => {
                args!["-preset", pick("veryfast", "medium", "slow")]
            }
            Codec::Vp9 => args![
                "-deadline",
                "good",
                "-row-mt",
                "1",
                "-cpu-used",
                pick("5", "2", "1")
            ],
            Codec::SvtAv1 => args!["-preset", pick("10", "8", "5")],
            Codec::AomAv1 => args!["-row-mt", "1", "-cpu-used", pick("8", "6", "4")],
            Codec::Nvenc => args!["-preset", pick("p2", "p4", "p7")],
            Codec::Amf => args!["-quality", pick("speed", "balanced", "quality")],
            Codec::VideoToolbox | Codec::Vaapi => Vec::new(),
        }
    }

    fn quality(self, crf: u8) -> Vec<String> {
        match self {
            Codec::X264 | Codec::X265 | Codec::SvtAv1 => args!["-crf", crf],
            Codec::Vp9 | Codec::AomAv1 => args!["-crf", crf, "-b:v", "0"],
            Codec::Nvenc => args!["-rc", "vbr", "-cq", crf, "-b:v", "0"],
            Codec::Qsv => args!["-global_quality", crf],
            Codec::Amf => args!["-rc", "cqp", "-qp_i", crf, "-qp_p", crf],
            // VideoToolbox runs 1-100, higher is better.
            Codec::VideoToolbox => args!["-q:v", 100u32.saturating_sub(u32::from(crf) * 2).max(1)],
            Codec::Vaapi => args!["-qp", crf],
        }
    }

    /// Rate control with a VBV ceiling where the encoder supports one.
    fn bitrate(self, kbps: u32, two_pass: bool) -> Vec<String> {
        let rate = format!("{kbps}k");
        match self {
            // SVT-AV1 rejects maxrate in VBR mode.
            Codec::SvtAv1 | Codec::AomAv1 => args!["-b:v", rate],
            Codec::Vp9 => args![
                "-b:v",
                rate,
                "-minrate",
                rate,
                "-maxrate",
                rate,
                "-bufsize",
                format!("{}k", kbps * 2)
            ],
            _ => {
                let max = if two_pass { kbps * 3 / 2 } else { kbps };
                args![
                    "-b:v",
                    rate,
                    "-maxrate",
                    format!("{max}k"),
                    "-bufsize",
                    format!("{}k", kbps * 2)
                ]
            }
        }
    }
}

/// Hardware encoders can be compiled in without usable hardware, so try one.
async fn works(tools: &Tools, codec: Codec) -> bool {
    let mut a = args!["-hide_banner", "-v", "error", "-nostdin"];
    if codec == Codec::Vaapi {
        a.extend(args!["-vaapi_device", "/dev/dri/renderD128"]);
    }
    a.extend(args!["-f", "lavfi", "-i", "color=s=320x240:d=0.2"]);
    if codec == Codec::Vaapi {
        a.extend(args!["-vf", "format=nv12,hwupload"]);
    }
    a.extend(args!["-c:v", codec.name(), "-f", "null", "-"]);
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    ffmpeg::output(&tools.ffmpeg, &a).await.is_ok()
}

async fn gpu_codec(tools: &Tools) -> Result<Codec, String> {
    let candidates: &[Codec] = if cfg!(target_os = "macos") {
        &[Codec::VideoToolbox]
    } else if cfg!(windows) {
        &[Codec::Nvenc, Codec::Qsv, Codec::Amf]
    } else {
        &[Codec::Nvenc, Codec::Vaapi]
    };
    for &codec in candidates {
        if works(tools, codec).await {
            return Ok(codec);
        }
    }
    Err("No usable H.264 hardware encoder found. Choose a CPU encoder.".into())
}

/// Pick the codec and output extension.
async fn choose(
    tools: &Tools,
    opts: &TrimOptions,
    input: &Path,
) -> Result<(Codec, String), String> {
    let source_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let mut ext = match opts.container {
        Container::Keep => source_ext,
        Container::Mp4 => "mp4".into(),
        Container::Webm => "webm".into(),
        Container::Mkv => "mkv".into(),
    };
    let h26x = matches!(
        opts.encoder,
        Encoder::H264 | Encoder::H264Gpu | Encoder::H265
    );
    if ext == "webm" && h26x {
        if opts.container == Container::Webm {
            return Err("WebM cannot hold H.264/H.265. Pick MP4, MKV, or AV1.".into());
        }
        ext = "mp4".into();
    }
    // .m4v selects ffmpeg's raw MPEG-4 muxer and .wmv cannot hold these codecs
    // dependably; the legacy containers cannot carry AV1 (or HEVC, except TS).
    let unfit = matches!(ext.as_str(), "m4v" | "wmv")
        || (opts.encoder == Encoder::Av1 && matches!(ext.as_str(), "mov" | "avi" | "ts" | "flv"))
        || (opts.encoder == Encoder::H265 && matches!(ext.as_str(), "avi" | "flv"));
    if unfit {
        ext = "mp4".into();
    }

    let codec = match opts.encoder {
        Encoder::Auto if ext == "webm" => Codec::Vp9,
        Encoder::Auto | Encoder::H264 => Codec::X264,
        Encoder::H264Gpu => gpu_codec(tools).await?,
        Encoder::H265 => Codec::X265,
        Encoder::Av1 => {
            let list = ffmpeg::output(&tools.ffmpeg, &["-hide_banner", "-encoders"]).await?;
            if list.contains("libsvtav1") {
                Codec::SvtAv1
            } else {
                Codec::AomAv1
            }
        }
    };
    Ok((codec, ext))
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "bytetrim-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn path_arg(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| "The file path is not valid Unicode".into())
}

fn metadata_args(strip: bool) -> Vec<String> {
    if strip {
        args![
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-fflags",
            "+bitexact"
        ]
    } else {
        args!["-map_metadata", "0"]
    }
}

/// Compress a video or audio file. Returns the output path and an optional note.
pub async fn process(
    tools: &Tools,
    input: &Path,
    kind: Kind,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<(PathBuf, Option<String>), String> {
    let mut media = probe::probe(tools, input).await?;
    let range = clip(opts, media.duration)?;
    if let Some((_, length)) = range {
        media.duration = Some(length);
    }
    if opts.mode == Mode::Strip {
        return strip(tools, input, kind, &media, range, opts, cancel, progress).await;
    }
    match kind {
        Kind::Video => video(tools, input, &media, range, None, opts, cancel, progress).await,
        _ => audio(tools, input, &media, range, opts, cancel, progress).await,
    }
}

/// Copy the streams into a fresh container, leaving metadata behind.
async fn strip(
    tools: &Tools,
    input: &Path,
    kind: Kind,
    media: &Media,
    range: Option<(f64, f64)>,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<(PathBuf, Option<String>), String> {
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .ok_or("The file has no extension")?
        .to_ascii_lowercase();
    let output = reserve_output(input, opts.output_dir.as_deref(), &ext)?;
    let mut a = args!["-y"];
    a.extend(seek_args(range));
    a.extend(args!["-i", path_arg(input)?]);
    // Data streams are left out on purpose: cameras log GPS tracks there.
    // Audio files also lose cover art, which can carry its own EXIF.
    if kind == Kind::Video {
        a.extend(args!["-map", "0:V?", "-map", "0:a?", "-map", "0:s?"]);
    } else {
        a.extend(args!["-map", "0:a"]);
    }
    a.extend(args!["-c", "copy"]);
    a.extend(metadata_args(true));
    if ext == "m4v" {
        a.extend(args!["-f", "mp4"]);
    }
    a.push(path_arg(&output)?);
    let duration = media.duration.unwrap_or(0.0);
    let result = ffmpeg::run(&tools.ffmpeg, &a, None, cancel, |t| {
        if duration > 0.0 {
            progress((t / duration * 100.0).min(99.0), "Stripping");
        }
    })
    .await;
    if let Err(e) = result {
        let _ = fs::remove_file(&output);
        return Err(e);
    }
    Ok((output, None))
}

/// Seconds of video a preview encodes.
pub const SAMPLE_SECONDS: f64 = 5.0;

pub struct Sample {
    pub path: PathBuf,
    /// Where the sample begins in the source file, and how long it is.
    pub start: f64,
    pub length: f64,
    /// Seconds the full encode would cover.
    pub total: f64,
    pub note: Option<String>,
}

/// Encode a few seconds into `opts.output_dir` with the bitrate, size and codec
/// the whole file would get. `at` is where to start, else the middle.
pub async fn sample(
    tools: &Tools,
    input: &Path,
    opts: &TrimOptions,
    at: Option<f64>,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<Sample, String> {
    let mut media = probe::probe(tools, input).await?;
    let range = clip(opts, media.duration)?;
    if let Some((_, length)) = range {
        media.duration = Some(length);
    }
    let total = media
        .duration
        .ok_or("Cannot read the duration, so there is no preview")?;
    let length = total.min(SAMPLE_SECONDS);
    let last = total - length;
    let start = range.map_or(0.0, |r| r.0) + at.map_or(last / 2.0, |a| a.clamp(0.0, last));
    let window = Some((start, length));
    let (path, note) = video(tools, input, &media, range, window, opts, cancel, progress).await?;
    Ok(Sample {
        path,
        start,
        length,
        total,
        note,
    })
}

async fn video(
    tools: &Tools,
    input: &Path,
    media: &Media,
    range: Option<(f64, f64)>,
    // Encode only this part, budgeted as a piece of the whole.
    window: Option<(f64, f64)>,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<(PathBuf, Option<String>), String> {
    let stream = media.video.as_ref().ok_or("No video stream found")?;
    if opts.mode == Mode::Target && media.duration.is_none() {
        return Err("Cannot read the duration; use Quality (CRF) mode".into());
    }
    let duration = media.duration.unwrap_or(0.0);
    let (codec, ext) = choose(tools, opts, input).await?;

    let audio_wanted = opts.audio_bitrate.filter(|_| media.has_audio);
    let (cap, mut video_kbps, audio_kbps) = match opts.mode {
        Mode::Target => {
            let cap = target_bytes(opts.target_mb)?;
            // Older containers carry noticeably more overhead than MP4/MKV.
            let budget = match ext.as_str() {
                "ts" | "avi" | "flv" => (cap as f64 * 0.93) as u64,
                _ => cap,
            };
            let (mut v, a) = split_budget(budget, duration, audio_wanted)?;
            // Spending more bits than the source has only inflates the file.
            if let Some(source) = media.bitrate_kbps {
                v = v.min((source as u32).max(MIN_VIDEO_KBPS as u32));
            }
            (Some(cap), v, a)
        }
        _ => (None, 0, audio_wanted.unwrap_or(0)),
    };
    let two_pass = cap.is_some() && opts.two_pass && codec.supports_two_pass();

    let auto = opts.resolution == Some(0);
    // Very thin budgets also drop frames when the frame rate is left to us.
    let fps_cap = opts.fps.or(match video_kbps {
        _ if !auto || cap.is_none() => None,
        0..60 => Some(15),
        60..150 => Some(24),
        _ => None,
    });
    let mut resolution = match cap {
        _ if !auto => opts.resolution,
        Some(_) => {
            let fps = fps_cap.map_or(stream.fps, |f| stream.fps.min(f64::from(f)));
            auto_cap(stream.width, stream.height, fps, video_kbps)
        }
        None => None,
    };
    let filters = |resolution: Option<u32>| {
        let (width, height) = scaled_size(stream.width, stream.height, resolution);
        let mut filters = Vec::new();
        if let Some(fps) = fps_cap.filter(|&f| stream.fps > f64::from(f) + 0.5) {
            filters.push(format!("fps={fps}"));
        }
        filters.push(format!("scale={width}:{height}"));
        filters.push(if codec == Codec::Vaapi {
            "format=nv12,hwupload".into()
        } else {
            "format=yuv420p".into()
        });
        filters.join(",")
    };

    let input_arg = path_arg(input)?;
    let mut head = Vec::new();
    if codec == Codec::Vaapi {
        head.extend(args!["-vaapi_device", "/dev/dri/renderD128"]);
    }
    head.push("-y".into());
    head.extend(seek_args(window.or(range)));
    head.extend(args!["-i", input_arg, "-map", "0:v:0"]);
    let encoded = window.map_or(duration, |w| w.1);

    let output = reserve_output(input, opts.output_dir.as_deref(), &ext)?;
    let result = async {
        let temp = TempDir::new()?;
        let passes = if two_pass { 2 } else { 1 };
        for attempt in 1..=MAX_ATTEMPTS {
            for pass in 1..=passes {
                let mut a = head.clone();
                let analysing = two_pass && pass == 1;
                if audio_kbps > 0 && !analysing {
                    let encoder = if ext == "webm" { "libopus" } else { "aac" };
                    a.extend(args![
                        "-map",
                        "0:a:0",
                        "-c:a",
                        encoder,
                        "-b:a",
                        format!("{audio_kbps}k")
                    ]);
                } else {
                    a.push("-an".into());
                }
                a.extend(args!["-vf", filters(resolution), "-c:v", codec.name()]);
                a.extend(codec.preset(opts.speed));
                match cap {
                    Some(_) => a.extend(codec.bitrate(video_kbps, two_pass)),
                    None => a.extend(codec.quality(opts.crf.clamp(18, 32))),
                }
                if two_pass {
                    if codec == Codec::X265 {
                        // Relative name: drive-letter colons break x265-params.
                        a.extend(args!["-x265-params", format!("pass={pass}:stats=x265.log")]);
                    } else {
                        a.extend(args![
                            "-pass:v",
                            pass,
                            "-passlogfile:v",
                            path_arg(&temp.0.join("pass"))?
                        ]);
                    }
                }
                if codec == Codec::X265 && ext != "mkv" {
                    a.extend(args!["-tag:v", "hvc1"]);
                }
                if analysing {
                    a.extend(args!["-f", "null", "-"]);
                } else {
                    a.extend(metadata_args(opts.strip_metadata));
                    if ext == "mp4" || ext == "mov" {
                        a.extend(args!["-movflags", "+faststart"]);
                    }
                    a.push(path_arg(&output)?);
                }

                let stage = match (attempt, analysing) {
                    (1, true) => "Analysing",
                    (1, false) => "Encoding",
                    _ => "Tightening size",
                };
                ffmpeg::run(&tools.ffmpeg, &a, Some(&temp.0), cancel, |t| {
                    if encoded > 0.0 {
                        let done = (t / encoded).min(1.0) + f64::from(pass - 1);
                        progress((done / f64::from(passes) * 100.0).min(99.0), stage);
                    }
                })
                .await?;
            }

            let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
            match cap {
                Some(cap) if window.is_none() && size > cap => {
                    let at_floor = video_kbps <= MIN_VIDEO_KBPS as u32;
                    // An encoder that overshoots at its lowest rate needs a
                    // smaller picture, which only automatic resolution allows.
                    let short = scaled_size(stream.width, stream.height, resolution);
                    let smaller = LADDER
                        .into_iter()
                        .find(|&step| auto && step < short.0.min(short.1));
                    if attempt == MAX_ATTEMPTS || (at_floor && smaller.is_none()) {
                        return Err(format!(
                            "Could not get under {} MB. Raise the target or cut a shorter clip.",
                            opts.target_mb
                        ));
                    }
                    if at_floor || attempt >= 2 {
                        resolution = smaller.or(resolution);
                    }
                    let factor = cap as f64 / size as f64 * 0.95;
                    video_kbps =
                        ((f64::from(video_kbps) * factor) as u32).max(MIN_VIDEO_KBPS as u32);
                }
                _ => break,
            }
        }
        Ok(())
    }
    .await;

    if let Err(e) = result {
        let _ = fs::remove_file(&output);
        return Err(e);
    }
    let source_ext = input.extension().and_then(|e| e.to_str()).unwrap_or("");
    let (width, height) = scaled_size(stream.width, stream.height, resolution);
    let note = if auto && height.min(width) < stream.width.min(stream.height) {
        Some(format!("Scaled to {}p to stay sharp", width.min(height)))
    } else if opts.two_pass && cap.is_some() && !two_pass {
        Some(format!("{} ran single-pass", codec.name()))
    } else if opts.container == Container::Keep && !source_ext.eq_ignore_ascii_case(&ext) {
        Some(format!("Saved as .{ext}"))
    } else {
        None
    };
    Ok((output, note))
}

async fn audio(
    tools: &Tools,
    input: &Path,
    media: &Media,
    range: Option<(f64, f64)>,
    opts: &TrimOptions,
    cancel: &CancellationToken,
    progress: Progress<'_>,
) -> Result<(PathBuf, Option<String>), String> {
    if !media.has_audio {
        return Err("No audio stream found".into());
    }
    let wanted = opts
        .audio_bitrate
        .ok_or("Audio is set to Mute, so there is nothing to keep")?;
    let source_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // "Auto" keeps the source codec where it is lossy. WAV and FLAC cannot be
    // bitrate-compressed, so they become MP3.
    let (encoder, ext) = match (opts.audio_format, source_ext.as_str()) {
        (AudioFormat::Auto, "m4a") => ("aac", "m4a"),
        (AudioFormat::Auto | AudioFormat::Aac, "aac") => ("aac", "aac"),
        (AudioFormat::Auto, "ogg") => ("libopus", "ogg"),
        (AudioFormat::Auto, "opus") | (AudioFormat::Opus, _) => ("libopus", "opus"),
        (AudioFormat::Auto | AudioFormat::Mp3, _) => ("libmp3lame", "mp3"),
        (AudioFormat::Aac, _) => ("aac", "m4a"),
    };
    let duration = media.duration.unwrap_or(0.0);
    let cap = match opts.mode {
        Mode::Target => Some(target_bytes(opts.target_mb)?),
        _ => None,
    };
    let mut kbps = wanted;
    // Re-encoding a lossy file above its own bitrate only makes it bigger.
    if !matches!(source_ext.as_str(), "wav" | "flac") {
        if let Some(source) = media.bitrate_kbps {
            kbps = kbps.min((source as u32).max(MIN_AUDIO_KBPS));
        }
    }
    if let Some(cap) = cap {
        if duration <= 0.0 {
            return Err("Cannot read the duration".into());
        }
        kbps = kbps.min(total_kbps(cap, duration) as u32);
    }

    let output = reserve_output(input, opts.output_dir.as_deref(), ext)?;
    let input_arg = path_arg(input)?;
    let result = async {
        for attempt in 1..=MAX_ATTEMPTS {
            if encoder == "libmp3lame" {
                // LAME rounds to the nearest legal rate, which may round up.
                kbps = MP3_RATES.into_iter().rfind(|&r| r <= kbps).unwrap_or(0);
            }
            if kbps < MIN_AUDIO_KBPS {
                return Err(too_small(duration, f64::from(MIN_AUDIO_KBPS)));
            }
            let mut a = args!["-y"];
            a.extend(seek_args(range));
            a.extend(args!["-i", input_arg, "-map", "0:a:0", "-vn"]);
            a.extend(args!["-c:a", encoder, "-b:a", format!("{kbps}k")]);
            a.extend(metadata_args(opts.strip_metadata));
            a.push(path_arg(&output)?);
            ffmpeg::run(&tools.ffmpeg, &a, None, cancel, |t| {
                if duration > 0.0 {
                    progress((t / duration * 100.0).min(99.0), "Encoding");
                }
            })
            .await?;

            let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
            match cap {
                Some(cap) if size > cap => {
                    if attempt == MAX_ATTEMPTS {
                        return Err("Could not fit the target size".into());
                    }
                    kbps = (f64::from(kbps) * cap as f64 / size as f64 * 0.95) as u32;
                }
                _ => break,
            }
        }
        Ok(())
    }
    .await;

    if let Err(e) = result {
        let _ = fs::remove_file(&output);
        return Err(e);
    }
    Ok((output, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_stays_under_target() {
        let cap = target_bytes(9.5).unwrap();
        let (v, a) = split_budget(cap, 60.0, Some(128)).unwrap();
        assert_eq!(a, 128);
        assert!(f64::from(v + a) * 1000.0 / 8.0 * 60.0 < cap as f64);
    }

    #[test]
    fn audio_shrinks_on_tight_budgets_and_impossible_targets_fail() {
        let cap = target_bytes(9.5).unwrap();
        assert!(split_budget(cap, 600.0, Some(192)).unwrap().1 < 192);
        assert!(split_budget(cap, 7200.0, Some(128)).is_err());
        assert!(target_bytes(0.0).is_err());
        assert!(target_bytes(f64::NAN).is_err());
    }

    #[test]
    fn auto_resolution_follows_the_bitrate() {
        assert_eq!(auto_cap(1920, 1080, 30.0, 8000), None);
        assert_eq!(auto_cap(1920, 1080, 30.0, 1500), Some(720));
        assert_eq!(auto_cap(3840, 2160, 60.0, 700), Some(360));
    }

    #[test]
    fn scaling_caps_the_short_side_with_even_dimensions() {
        assert_eq!(scaled_size(1920, 1080, Some(720)), (1280, 720));
        assert_eq!(scaled_size(1080, 1920, Some(720)), (720, 1280));
        assert_eq!(scaled_size(641, 361, None), (642, 362));
        assert_eq!(scaled_size(640, 360, Some(1080)), (640, 360));
    }
}
