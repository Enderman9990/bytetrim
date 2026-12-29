//! Clipboard files, cut-timeline thumbnails and image previews.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::Serialize;

use crate::ffmpeg::{self, Tools};
use crate::options::TrimOptions;
use crate::{photo, probe};

/// Files on the clipboard, or else a copied picture saved into `pictures` so its
/// trimmed copy lands somewhere findable.
pub fn paste(clipboard: &mut arboard::Clipboard, pictures: &Path) -> Result<Vec<String>, String> {
    if let Ok(files) = clipboard.get().file_list() {
        if !files.is_empty() {
            return Ok(files.iter().map(|p| p.display().to_string()).collect());
        }
    }
    let Ok(image) = clipboard.get_image() else {
        return Ok(Vec::new());
    };
    let buffer = image::RgbaImage::from_raw(
        image.width as u32,
        image.height as u32,
        image.bytes.into_owned(),
    )
    .ok_or("The copied picture could not be read")?;
    let dir = pictures.join("ByteTrim");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let path = dir.join(format!("pasted-{stamp}.png"));
    buffer.save(&path).map_err(|e| e.to_string())?;
    Ok(vec![path.display().to_string()])
}

/// Put finished files on the clipboard, ready to paste into a chat or folder.
pub fn copy(clipboard: &mut arboard::Clipboard, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() || paths.iter().any(|p| !p.is_file()) {
        return Err("Those files are no longer there".into());
    }
    clipboard
        .set()
        .file_list(paths)
        .map_err(|e| format!("Cannot copy: {e}"))
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{encoded}")
}

/// `count` small frames spread evenly across a video.
pub async fn thumbnails(
    tools: &Tools,
    input: &Path,
    duration: f64,
    count: u32,
) -> Result<Vec<String>, String> {
    let input = input.to_str().ok_or("The file path is not valid Unicode")?;
    let mut frames = Vec::new();
    for i in 0..count.min(20) {
        let at = format!("{:.3}", duration * (f64::from(i) + 0.5) / f64::from(count));
        let out = ffmpeg::command(&tools.ffmpeg)
            .args(["-v", "error", "-ss", &at, "-i", input, "-frames:v", "1"])
            .args(["-vf", "scale=160:-2", "-f", "image2pipe", "-c:v", "mjpeg"])
            .arg("pipe:1")
            .output()
            .await
            .map_err(|e| e.to_string())?;
        if out.status.success() && !out.stdout.is_empty() {
            frames.push(data_url("image/jpeg", &out.stdout));
        }
    }
    Ok(frames)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePreview {
    pub before: String,
    pub after: String,
    pub size_label: String,
    pub note: Option<String>,
}

/// Something every web view can show: HEIC and TIFF are turned into PNG.
fn viewable(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        _ => None,
    };
    let data = fs::read(path).map_err(|e| e.to_string())?;
    if let Some(mime) = mime {
        return Ok(data_url(mime, &data));
    }
    let image = if photo::is_heif(path) {
        let decoded = heif_oxide::decode_bytes(&data).map_err(|e| format!("HEIC: {e}"))?;
        image::RgbaImage::from_raw(decoded.width, decoded.height, decoded.to_rgba8())
            .map(image::DynamicImage::ImageRgba8)
            .ok_or("HEIC: unexpected pixel buffer")?
    } else {
        image::load_from_memory(&data).map_err(|e| e.to_string())?
    };
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(data_url("image/png", png.get_ref()))
}

/// Compress a copy into the preview folder and return both pictures.
pub fn image_preview(input: &Path, opts: &TrimOptions) -> Result<ImagePreview, String> {
    // Its own folder: video previews clear theirs whenever one starts.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "bytetrim-image-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = compare(input, opts, &dir);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn compare(input: &Path, opts: &TrimOptions, dir: &Path) -> Result<ImagePreview, String> {
    let mut opts = opts.clone();
    opts.output_dir = Some(dir.display().to_string());
    let (output, note) = photo::process(input, &opts)?;
    let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
    Ok(ImagePreview {
        before: viewable(input)?,
        after: viewable(&output)?,
        size_label: probe::format_size(size),
        note,
    })
}
