//! File discovery and inspection: size, media type, dimensions, duration and
//! the privacy-relevant metadata a file is carrying.

use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use image::{ImageDecoder, ImageReader};
use serde::Serialize;
use serde_json::Value;

use crate::ffmpeg::{self, Tools};

const MAX_FILES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Video,
    Audio,
    Image,
    Pdf,
}

/// Every extension `kind_of` accepts, for the right-click menu.
pub const EXTENSIONS: [&str; 26] = [
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "ts", "flv", "wmv", "mp3", "wav", "flac", "m4a",
    "aac", "ogg", "opus", "png", "jpg", "jpeg", "webp", "heic", "heif", "tiff", "tif", "bmp",
    "pdf",
];

pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "ts" | "flv" | "wmv" => Some(Kind::Video),
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" => Some(Kind::Audio),
        "png" | "jpg" | "jpeg" | "webp" | "heic" | "heif" | "tiff" | "tif" | "bmp" => {
            Some(Kind::Image)
        }
        "pdf" => Some(Kind::Pdf),
        _ => None,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub size_label: String,
    pub kind: Kind,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    pub fps: Option<f64>,
    pub has_audio: bool,
    pub pages: Option<usize>,
    pub metadata_tags: Vec<String>,
    pub has_gps: bool,
    pub error: Option<String>,
}

/// Decimal units, matching the MB used for size targets.
pub fn format_size(bytes: u64) -> String {
    match bytes {
        b if b < 1_000 => format!("{b} B"),
        b if b < 1_000_000 => format!("{:.1} KB", b as f64 / 1e3),
        b if b < 1_000_000_000 => format!("{:.2} MB", b as f64 / 1e6),
        b => format!("{:.2} GB", b as f64 / 1e9),
    }
}

/// For the converter: files stay as given, since FFmpeg reads far more than
/// the list below; folders become the media inside them.
pub fn expand(paths: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if Path::new(path).is_dir() {
            let inside = collect(std::slice::from_ref(path));
            out.extend(inside.into_iter().filter(|f| kind_of(f) != Some(Kind::Pdf)));
        } else {
            out.push(PathBuf::from(path));
        }
    }
    out
}

/// Expand dropped files and folders into a flat, sorted list of supported media.
pub fn collect(paths: &[String]) -> Vec<PathBuf> {
    fn walk(path: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        if out.len() >= MAX_FILES {
            return;
        }
        if path.is_dir() {
            if depth == 0 {
                return;
            }
            let Ok(entries) = fs::read_dir(path) else {
                return;
            };
            let mut children: Vec<PathBuf> = entries
                .flatten()
                // Never follow links while walking; they can form cycles.
                .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
                .map(|e| e.path())
                .collect();
            children.sort();
            for child in children {
                walk(&child, depth - 1, out);
            }
        } else if kind_of(path).is_some() && path.is_file() {
            out.push(path.to_path_buf());
        }
    }

    let mut out = Vec::new();
    for path in paths {
        walk(Path::new(path), 8, &mut out);
    }
    out
}

pub async fn inspect(path: &Path, tools: Result<&Tools, &String>) -> FileInfo {
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let kind = kind_of(path).unwrap_or(Kind::Video);
    let mut info = FileInfo {
        path: path.display().to_string(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size,
        size_label: format_size(size),
        kind,
        width: None,
        height: None,
        duration: None,
        fps: None,
        has_audio: false,
        pages: None,
        metadata_tags: Vec::new(),
        has_gps: false,
        error: None,
    };

    let result = match (kind, tools) {
        (Kind::Image, _) => inspect_image(path, &mut info),
        (Kind::Pdf, _) => crate::pdf::inspect(path).map(|pdf| {
            info.pages = Some(pdf.pages);
            info.metadata_tags = pdf.tags;
        }),
        (_, Ok(tools)) => probe(tools, path).await.map(|media| {
            info.duration = media.duration;
            if let Some(v) = media.video {
                info.width = Some(v.width);
                info.height = Some(v.height);
                info.fps = Some(v.fps);
            }
            info.has_audio = media.has_audio;
            info.has_gps = media.has_gps;
            info.metadata_tags = media.tags;
        }),
        (_, Err(e)) => Err(e.clone()),
    };
    info.error = result.err();
    info
}

fn dimensions(path: &Path) -> Result<(u32, u32), String> {
    if crate::photo::is_heif(path) {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        let meta = heif_oxide::read_metadata(&data).map_err(|e| format!("HEIC: {e}"))?;
        return Ok((meta.width, meta.height));
    }
    let mut decoder = ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    use image::metadata::Orientation::*;
    Ok(match decoder.orientation() {
        Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (h, w),
        _ => (w, h),
    })
}

fn inspect_image(path: &Path, info: &mut FileInfo) -> Result<(), String> {
    let (w, h) = dimensions(path)?;
    info.width = Some(w);
    info.height = Some(h);

    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if let Ok(exif) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) {
        use exif::Tag;
        let has = |tag: Tag| exif.fields().any(|f| f.tag == tag);
        info.has_gps = has(Tag::GPSLatitude) || has(Tag::GPSLongitude);
        if info.has_gps {
            info.metadata_tags.push("GPS location".into());
        }
        for (tag, label) in [
            (Tag::Make, "Camera make"),
            (Tag::Model, "Camera model"),
            (Tag::BodySerialNumber, "Camera serial"),
            (Tag::LensModel, "Lens"),
            (Tag::LensSerialNumber, "Lens serial"),
            (Tag::DateTimeOriginal, "Capture time"),
            (Tag::Software, "Software"),
            (Tag::Artist, "Artist"),
            (Tag::Copyright, "Copyright"),
        ] {
            if has(tag) {
                info.metadata_tags.push(label.into());
            }
        }
        if info.metadata_tags.is_empty() && exif.fields().len() > 0 {
            info.metadata_tags.push("EXIF".into());
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct VideoStream {
    /// Display size, i.e. after any rotation flag is applied.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

#[derive(Debug)]
pub struct Media {
    pub duration: Option<f64>,
    pub video: Option<VideoStream>,
    pub has_audio: bool,
    /// Overall bitrate of the source in kbit/s.
    pub bitrate_kbps: Option<f64>,
    pub tags: Vec<String>,
    pub has_gps: bool,
}

pub async fn probe(tools: &Tools, path: &Path) -> Result<Media, String> {
    let path = path.to_str().ok_or("The file path is not valid Unicode")?;
    let json = ffmpeg::output(
        &tools.ffprobe,
        &[
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            path,
        ],
    )
    .await?;
    parse_probe(&serde_json::from_str(&json).map_err(|e| e.to_string())?)
}

fn number(v: &Value) -> Option<f64> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| v.as_f64())
}

fn frame_rate(v: &Value) -> f64 {
    v.as_str()
        .and_then(|s| s.split_once('/'))
        .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?))
        .filter(|f| f.is_finite())
        .unwrap_or(0.0)
}

fn parse_probe(json: &Value) -> Result<Media, String> {
    let streams = json["streams"].as_array().ok_or("No media streams found")?;
    let video = streams
        .iter()
        // Cover art is reported as a video stream; it is not one.
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .map(|s| {
            let mut width = s["width"].as_u64().unwrap_or(0) as u32;
            let mut height = s["height"].as_u64().unwrap_or(0) as u32;
            let rotation = s["side_data_list"]
                .as_array()
                .and_then(|l| l.iter().find_map(|d| number(&d["rotation"])))
                .or_else(|| number(&s["tags"]["rotate"]))
                .unwrap_or(0.0);
            if (rotation.abs() as i64) % 180 == 90 {
                std::mem::swap(&mut width, &mut height);
            }
            let fps = match frame_rate(&s["avg_frame_rate"]) {
                f if f > 0.0 => f,
                _ => frame_rate(&s["r_frame_rate"]),
            };
            VideoStream { width, height, fps }
        });

    let mut tags = Vec::new();
    let mut has_gps = false;
    let tag_maps = std::iter::once(&json["format"]["tags"])
        .chain(streams.iter().map(|s| &s["tags"]))
        .filter_map(Value::as_object);
    for key in tag_maps.flat_map(|m| m.keys()) {
        let key = key.to_ascii_lowercase();
        let label = if key.contains("location") || key.contains("gps") {
            has_gps = true;
            "GPS location"
        } else if key.ends_with("make") {
            "Camera make"
        } else if key.ends_with("model") {
            "Camera model"
        } else if key.contains("serial") {
            "Serial number"
        } else if key.contains("creation") || key == "date" {
            "Date"
        } else if key == "artist" || key == "author" {
            "Artist"
        } else if key == "title" || key == "comment" || key == "album" {
            "Tags"
        } else {
            continue;
        };
        if !tags.iter().any(|t| t == label) {
            tags.push(label.to_string());
        }
    }
    // GPS first: it is the one people care about.
    tags.sort_by_key(|t| t != "GPS location");

    let duration = number(&json["format"]["duration"]).filter(|d| *d > 0.0);
    Ok(Media {
        duration,
        video,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
        bitrate_kbps: number(&json["format"]["bit_rate"]).map(|b| b / 1000.0),
        tags,
        has_gps,
    })
}
