//! "What's hidden in this file": the private details a file carries, with their
//! values, so they can be seen before cleaning and checked afterwards.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use img_parts::{jpeg::Jpeg, png::Png};
use lopdf::{Document, Object};
use serde::Serialize;
use serde_json::Value;

use crate::ffmpeg::{self, Tools};
use crate::probe::Kind;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Detail {
    pub label: String,
    pub value: String,
}

const MAX_DETAILS: usize = 200;
const MAX_VALUE: usize = 200;
/// Container bookkeeping that says nothing about a person.
const BORING: [&str; 9] = [
    "major_brand",
    "minor_version",
    "compatible_brands",
    "encoder",
    "handler_name",
    "vendor_id",
    "language",
    "duration",
    "variant_bitrate",
];

fn detail(label: impl Into<String>, value: impl AsRef<str>) -> Detail {
    let clean: String = value
        .as_ref()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let clean = clean.trim();
    let mut value: String = clean.chars().take(MAX_VALUE).collect();
    if value.len() < clean.len() {
        value.push('…');
    }
    Detail {
        label: label.into(),
        value,
    }
}

/// Degrees, minutes and seconds with a hemisphere letter to signed degrees.
fn coordinate(exif: &exif::Exif, at: exif::Tag, side: exif::Tag) -> Option<f64> {
    let field = exif.get_field(at, exif::In::PRIMARY)?;
    let exif::Value::Rational(parts) = &field.value else {
        return None;
    };
    let degrees: f64 = parts
        .iter()
        .take(3)
        .zip([1.0, 60.0, 3600.0])
        .map(|(r, per)| r.to_f64() / per)
        .sum();
    let hemisphere = exif
        .get_field(side, exif::In::PRIMARY)
        .map(|f| f.display_value().to_string())
        .unwrap_or_default();
    let sign = if hemisphere.starts_with('S') || hemisphere.starts_with('W') {
        -1.0
    } else {
        1.0
    };
    degrees.is_finite().then_some(sign * degrees)
}

fn exif_details(data: &[u8], out: &mut Vec<Detail>) {
    use exif::Tag;
    let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(data)) else {
        return;
    };
    if let (Some(lat), Some(lon)) = (
        coordinate(&exif, Tag::GPSLatitude, Tag::GPSLatitudeRef),
        coordinate(&exif, Tag::GPSLongitude, Tag::GPSLongitudeRef),
    ) {
        out.push(detail("Location", format!("{lat:.5}, {lon:.5}")));
    }
    let named = [
        (Tag::Make, "Camera make"),
        (Tag::Model, "Camera model"),
        (Tag::BodySerialNumber, "Camera serial number"),
        (Tag::LensModel, "Lens"),
        (Tag::LensSerialNumber, "Lens serial number"),
        (Tag::DateTimeOriginal, "Taken"),
        (Tag::DateTime, "Changed"),
        (Tag::Software, "Software"),
        (Tag::Artist, "Artist"),
        (Tag::Copyright, "Copyright"),
        (Tag::ImageDescription, "Description"),
        (Tag::UserComment, "Comment"),
    ];
    for (tag, label) in named {
        if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
            let value = field.display_value().to_string();
            let value = value.trim_matches('"');
            if !value.is_empty() {
                out.push(detail(label, value));
            }
        }
    }
    // Everything else, apart from the flag that only says which way is up.
    let other = exif
        .fields()
        .filter(|f| f.tag != Tag::Orientation && !named.iter().any(|(t, _)| *t == f.tag))
        .count();
    if other > 0 {
        out.push(detail("Other camera fields", other.to_string()));
    }
}

fn text_chunks(data: &[u8], out: &mut Vec<Detail>) {
    if let Ok(png) = Png::from_bytes(data.to_vec().into()) {
        for chunk in png.chunks() {
            if matches!(&chunk.kind(), b"tEXt" | b"zTXt" | b"iTXt") {
                let body = chunk.contents();
                let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
                let key = String::from_utf8_lossy(&body[..end]).into_owned();
                let value = if chunk.kind() == *b"tEXt" {
                    String::from_utf8_lossy(body.get(end + 1..).unwrap_or_default()).into_owned()
                } else {
                    "(compressed or international text)".into()
                };
                out.push(detail(format!("Note: {key}"), value));
            }
        }
    }
    if let Ok(jpeg) = Jpeg::from_bytes(data.to_vec().into()) {
        for segment in jpeg.segments() {
            match segment.marker() {
                0xFE => out.push(detail(
                    "Comment",
                    String::from_utf8_lossy(segment.contents()),
                )),
                0xED => out.push(detail("IPTC press data", "present")),
                _ => {}
            }
        }
    }
}

fn contains(data: &[u8], needle: &[u8]) -> bool {
    data.windows(needle.len()).any(|w| w == needle)
}

fn image(path: &Path) -> Result<Vec<Detail>, String> {
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    exif_details(&data, &mut out);
    text_chunks(&data, &mut out);
    if contains(&data, b"<x:xmpmeta") {
        out.push(detail("XMP editing data", "present"));
    }
    Ok(out)
}

/// PDF strings are UTF-16 when marked so, and close enough to Latin-1 otherwise.
fn pdf_text(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xFE, 0xFF]) {
        Some(wide) => {
            let units: Vec<u16> = wide
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        None => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

fn document(path: &Path) -> Result<Vec<Detail>, String> {
    let doc: Document = crate::pdf::load(path)?;
    let mut out = Vec::new();
    let info = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|i| doc.dereference(i).ok())
        .and_then(|(_, i)| i.as_dict().ok());
    for (key, value) in info.into_iter().flat_map(|d| d.iter()) {
        let value = doc.dereference(value).map(|(_, v)| v);
        if let Ok(Object::String(bytes, _)) = value {
            out.push(detail(String::from_utf8_lossy(key), pdf_text(bytes)));
        }
    }
    if doc.catalog().is_ok_and(|c| c.has(b"Metadata")) {
        out.push(detail("XMP editing data", "present"));
    }
    Ok(out)
}

pub fn media_details(json: &Value) -> Vec<Detail> {
    let mut out: Vec<Detail> = Vec::new();
    let streams = json["streams"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let maps = std::iter::once(&json["format"]["tags"])
        .chain(streams.iter().map(|s| &s["tags"]))
        .filter_map(Value::as_object);
    for (key, value) in maps.flat_map(|m| m.iter()) {
        if BORING.contains(&key.to_ascii_lowercase().as_str()) {
            continue;
        }
        let Some(value) = value.as_str() else {
            continue;
        };
        let next = detail(key.replace('_', " "), value);
        if !next.value.is_empty() && !out.contains(&next) {
            out.push(next);
        }
    }
    // Where it was recorded matters most.
    out.sort_by_key(|d| !d.label.to_ascii_lowercase().contains("location"));
    out
}

pub async fn read(
    path: &Path,
    kind: Kind,
    tools: Result<&Tools, &String>,
) -> Result<Vec<Detail>, String> {
    let mut found = match kind {
        Kind::Image | Kind::Pdf => {
            let path = path.to_path_buf();
            tauri::async_runtime::spawn_blocking(move || match kind {
                Kind::Pdf => document(&path),
                _ => image(&path),
            })
            .await
            .map_err(|e| e.to_string())??
        }
        Kind::Video | Kind::Audio => {
            let tools = tools.map_err(Clone::clone)?;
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
            media_details(&serde_json::from_str(&json).map_err(|e| e.to_string())?)
        }
    };
    found.truncate(MAX_DETAILS);
    Ok(found)
}
