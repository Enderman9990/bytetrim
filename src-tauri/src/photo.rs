//! Image recompression. Pixels are decoded and re-encoded from scratch, so no
//! EXIF, XMP, GPS or serial-number data survives unless the user asks to keep it.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use image::codecs::webp::{WebPDecoder, WebPEncoder};
use image::{DynamicImage, ImageDecoder, ImageFormat as Format, ImageReader};
use img_parts::{DynImage, ImageEXIF, ImageICC};

use crate::options::{reserve_output, ImageFormat, Mode, TrimOptions};

pub fn is_heif(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("heic") || e.eq_ignore_ascii_case("heif"))
}

fn is_animated(data: &[u8], format: Format) -> bool {
    match format {
        Format::Png => PngDecoder::new(Cursor::new(data))
            .and_then(|d| d.is_apng())
            .unwrap_or(false),
        Format::WebP => WebPDecoder::new(Cursor::new(data)).is_ok_and(|d| d.has_animation()),
        _ => false,
    }
}

/// Whether a TIFF chains a second image directory (another page).
fn has_more_pages(data: &[u8]) -> bool {
    let little = data.starts_with(b"II");
    let read = |at: usize, len: usize| -> Option<usize> {
        let bytes = data.get(at..at.checked_add(len)?)?;
        let fold = |acc: usize, b: &u8| (acc << 8) | usize::from(*b);
        Some(if little {
            bytes.iter().rev().fold(0, fold)
        } else {
            bytes.iter().fold(0, fold)
        })
    };
    let next = || {
        let ifd = read(4, 4)?;
        read(ifd.checked_add(2 + read(ifd, 2)? * 12)?, 4)
    };
    next().is_some_and(|offset| offset != 0)
}

/// Set the EXIF orientation tag to "upright" in a raw TIFF block. Needed when
/// the pixels have already been rotated but the EXIF is being kept.
fn reset_orientation(tiff: &mut [u8]) {
    let little = tiff.starts_with(b"II");
    let read = |t: &[u8], at: usize, len: usize| -> Option<usize> {
        let bytes = t.get(at..at.checked_add(len)?)?;
        let fold = |acc: usize, b: &u8| (acc << 8) | usize::from(*b);
        Some(if little {
            bytes.iter().rev().fold(0, fold)
        } else {
            bytes.iter().fold(0, fold)
        })
    };
    let Some(ifd) = read(tiff, 4, 4) else { return };
    let Some(count) = read(tiff, ifd, 2) else {
        return;
    };
    for i in 0..count {
        let entry = ifd + 2 + i * 12;
        if read(tiff, entry, 2) == Some(0x0112) {
            if let Some(value) = tiff.get_mut(entry + 8..entry + 10) {
                value.copy_from_slice(&if little { [1, 0] } else { [0, 1] });
            }
            return;
        }
    }
}

struct Source {
    img: DynamicImage,
    format: Option<Format>,
    icc: Option<Vec<u8>>,
    exif: Option<img_parts::Bytes>,
    note: Option<String>,
}

fn decode_heif(data: &[u8], keep_metadata: bool) -> Result<Source, String> {
    let decoded = heif_oxide::decode_bytes(data).map_err(|e| format!("HEIC: {e}"))?;
    let (w, h) = (decoded.width, decoded.height);
    let rgba = image::RgbaImage::from_raw(w, h, decoded.to_rgba8())
        .ok_or("HEIC: unexpected pixel buffer")?;
    let mut img = DynamicImage::ImageRgba8(rgba);
    if decoded.channels() == 3 {
        img = DynamicImage::ImageRgb8(img.to_rgb8());
    }
    let exif = if keep_metadata {
        exif::Reader::new()
            .read_from_container(&mut Cursor::new(data))
            .ok()
            .map(|e| {
                let mut tiff = e.buf().to_vec();
                reset_orientation(&mut tiff);
                tiff.into()
            })
    } else {
        None
    };
    // The decoder already returns upright sRGB, so no profile is carried over.
    Ok(Source {
        img,
        format: None,
        icc: None,
        exif,
        note: None,
    })
}

fn decode_common(data: &[u8], keep_metadata: bool) -> Result<Source, String> {
    let reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let format = reader.format().ok_or("Unrecognised image data")?;
    if is_animated(data, format) {
        return Err("Animated images are not supported yet".into());
    }
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let icc = decoder.icc_profile().unwrap_or(None);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;

    let exif = if keep_metadata {
        DynImage::from_bytes(data.to_vec().into())
            .ok()
            .flatten()
            .and_then(|i| i.exif())
    } else {
        None
    };
    // Kept EXIF still carries the orientation flag; only bake it in when the
    // flag is about to be discarded.
    if exif.is_none() {
        img.apply_orientation(orientation);
    }
    let note = (format == Format::Tiff && has_more_pages(data))
        .then(|| "Only the first TIFF page was kept".to_string());
    Ok(Source {
        img,
        format: Some(format),
        icc,
        exif,
        note,
    })
}

fn flatten_on_white(img: &DynamicImage) -> DynamicImage {
    let mut rgba = img.to_rgba8();
    for p in rgba.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba).to_rgb8())
}

fn eight_bit(img: &DynamicImage) -> DynamicImage {
    if img.color().has_alpha() {
        DynamicImage::ImageRgba8(img.to_rgba8())
    } else {
        DynamicImage::ImageRgb8(img.to_rgb8())
    }
}

pub fn encode(img: &DynamicImage, format: Format, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    match format {
        Format::Jpeg => {
            let img = if img.color().has_alpha() {
                flatten_on_white(img)
            } else if img.color().has_color() {
                DynamicImage::ImageRgb8(img.to_rgb8())
            } else {
                DynamicImage::ImageLuma8(img.to_luma8())
            };
            img.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))
                .map_err(|e| e.to_string())?;
        }
        Format::Png => {
            let encoder =
                PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive);
            img.write_with_encoder(encoder).map_err(|e| e.to_string())?;
        }
        Format::WebP => {
            let img = eight_bit(img);
            if quality >= 100 {
                img.write_with_encoder(WebPEncoder::new_lossless(&mut out))
                    .map_err(|e| e.to_string())?;
            } else {
                let encoder = webp::Encoder::from_image(&img).map_err(str::to_string)?;
                out = encoder
                    .encode_simple(false, f32::from(quality))
                    .map_err(|e| format!("WebP encoding failed: {e:?}"))?
                    .to_vec();
            }
        }
        Format::Bmp | Format::Tiff => {
            let mut buffer = Cursor::new(Vec::new());
            let img = if format == Format::Bmp {
                eight_bit(img)
            } else {
                img.clone()
            };
            img.write_to(&mut buffer, format)
                .map_err(|e| e.to_string())?;
            out = buffer.into_inner();
        }
        _ => return Err("Unsupported image format".into()),
    }
    Ok(out)
}

/// Copy colour profile (and EXIF when kept) into the freshly encoded file.
fn attach(encoded: Vec<u8>, icc: Option<Vec<u8>>, exif: Option<img_parts::Bytes>) -> Vec<u8> {
    if icc.is_none() && exif.is_none() {
        return encoded;
    }
    match DynImage::from_bytes(encoded.clone().into()) {
        Ok(Some(mut img)) => {
            if let Some(icc) = icc {
                img.set_icc_profile(Some(icc.into()));
            }
            if exif.is_some() {
                img.set_exif(exif);
            }
            img.encoder().bytes().to_vec()
        }
        _ => encoded,
    }
}

/// Re-encode until the file is at most `cap` bytes: lower the quality first,
/// then shrink the picture. Returns the smallest attempt if nothing fits.
fn fit(
    img: &DynamicImage,
    format: Format,
    quality: u8,
    cap: u64,
    finish: &dyn Fn(Vec<u8>) -> Vec<u8>,
) -> Result<(Vec<u8>, Option<String>), String> {
    // Below this a photo looks worse than a smaller, cleaner one.
    const FLOOR: u8 = 40;
    let lossy = matches!(format, Format::Jpeg | Format::WebP);
    let floor = FLOOR.min(quality);
    let mut scaled = img.clone();
    loop {
        let resized = (scaled.width() != img.width())
            .then(|| format!("Resized to {}×{} to fit", scaled.width(), scaled.height()));
        let mut bytes = finish(encode(
            &scaled,
            format,
            if lossy { floor } else { quality },
        )?);
        if bytes.len() as u64 <= cap {
            if !lossy {
                return Ok((bytes, resized));
            }
            // The best quality that still fits.
            let (mut low, mut high, mut used) = (floor, quality.min(99), floor);
            while low < high {
                let middle = (low + high).div_ceil(2);
                let attempt = finish(encode(&scaled, format, middle)?);
                if attempt.len() as u64 <= cap {
                    (bytes, used, low) = (attempt, middle, middle);
                } else {
                    high = middle - 1;
                }
            }
            let note = resized
                .or_else(|| (used < quality).then(|| format!("Quality lowered to {used}% to fit")));
            return Ok((bytes, note));
        }
        if scaled.width().min(scaled.height()) <= 64 {
            return Ok((bytes, Some("Could not get under the size limit".into())));
        }
        let factor = (cap as f64 / bytes.len() as f64).sqrt().clamp(0.3, 0.92);
        let side = |v: u32| ((f64::from(v) * factor).round() as u32).max(1);
        scaled = img.resize_exact(
            side(scaled.width()),
            side(scaled.height()),
            image::imageops::FilterType::Lanczos3,
        );
    }
}

pub fn process(input: &Path, opts: &TrimOptions) -> Result<(PathBuf, Option<String>), String> {
    let data = fs::read(input).map_err(|e| e.to_string())?;
    let keep = !opts.strip_metadata;
    let source = if is_heif(input) {
        decode_heif(&data, keep)?
    } else {
        decode_common(&data, keep)?
    };
    let Source {
        img,
        format,
        icc,
        exif,
        mut note,
    } = source;

    let target = match opts.image_format {
        ImageFormat::Keep => format.unwrap_or_else(|| {
            note = Some("HEIC saved as JPEG".into());
            Format::Jpeg
        }),
        ImageFormat::Webp => Format::WebP,
        ImageFormat::Jpeg => Format::Jpeg,
        ImageFormat::Png => Format::Png,
    };
    if keep && matches!(target, Format::Bmp | Format::Tiff) {
        note = Some("BMP/TIFF output cannot carry metadata".into());
    }

    // A profile only applies if it describes the colour model we write (a CMYK
    // profile on RGB output would wreck the colours).
    let gray = !img.color().has_color() && matches!(target, Format::Jpeg | Format::Png);
    let icc = icc.filter(|p| p.get(16..20) == Some(if gray { b"GRAY" } else { b"RGB " }));

    let quality = opts.image_quality.clamp(1, 100);
    let finish = |encoded| attach(encoded, icc.clone(), exif.clone());
    let mut bytes = finish(encode(&img, target, quality)?);
    if let (Mode::Target, Ok(cap)) = (opts.mode, crate::video::target_bytes(opts.target_mb)) {
        if bytes.len() as u64 > cap {
            let (smaller, how) = fit(&img, target, quality, cap, &finish)?;
            bytes = smaller;
            note = how.or(note);
        }
    }

    let ext = match target {
        Format::Jpeg => "jpg",
        Format::Png => "png",
        Format::Bmp => "bmp",
        Format::Tiff => "tiff",
        _ => "webp",
    };
    let output = reserve_output(input, opts.output_dir.as_deref(), ext)?;
    if let Err(e) = fs::write(&output, bytes) {
        let _ = fs::remove_file(&output);
        return Err(e.to_string());
    }
    Ok((output, note))
}
