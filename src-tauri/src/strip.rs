//! Remove metadata without recompressing: pixels and samples stay untouched.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use img_parts::{jpeg::Jpeg, png::Png, ImageEXIF};

use crate::options::{reserve_output, TrimOptions};

fn orientation(data: &[u8]) -> u16 {
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(data))
        .ok()
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?
                .value
                .get_uint(0)
        })
        .and_then(|v| u16::try_from(v).ok())
        .filter(|v| (2..=8).contains(v))
        .unwrap_or(1)
}

/// An EXIF block holding nothing but the rotation flag, so photos taken
/// sideways still display upright.
fn orientation_only(value: u16) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    tiff.extend_from_slice(&value.to_le_bytes());
    tiff.extend_from_slice(&[0; 6]);
    tiff
}

pub fn jpeg(data: &[u8]) -> Result<Vec<u8>, String> {
    let rotation = orientation(data);
    let mut jpeg = Jpeg::from_bytes(data.to_vec().into()).map_err(|e| e.to_string())?;
    // APP1 = EXIF/XMP, APP13 = IPTC, FE = comment, APP2 "MPF" = extra images.
    jpeg.segments_mut().retain(|s| {
        !matches!(s.marker(), 0xE1 | 0xED | 0xFE)
            && !(s.marker() == 0xE2 && s.contents().starts_with(b"MPF"))
    });
    if rotation != 1 {
        jpeg.set_exif(Some(orientation_only(rotation).into()));
    }
    let mut out = jpeg.encoder().bytes().to_vec();
    // Phones append videos and depth maps (with their own GPS) after the image.
    let scan = out.windows(2).position(|w| w == [0xFF, 0xDA]);
    if let Some(scan) = scan {
        if let Some(end) = out[scan..].windows(2).position(|w| w == [0xFF, 0xD9]) {
            out.truncate(scan + end + 2);
        }
    }
    Ok(out)
}

fn png(data: &[u8]) -> Result<Vec<u8>, String> {
    let rotation = orientation(data);
    let mut png = Png::from_bytes(data.to_vec().into()).map_err(|e| e.to_string())?;
    png.chunks_mut()
        .retain(|c| !matches!(&c.kind(), b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME"));
    if rotation != 1 {
        png.set_exif(Some(orientation_only(rotation).into()));
    }
    Ok(png.encoder().bytes().to_vec())
}

fn webp(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.get(..4) != Some(b"RIFF") || data.get(8..12) != Some(b"WEBP") {
        return Err("Not a WebP file".into());
    }
    let rotation = orientation(data);
    let mut out = data[..12].to_vec();
    let mut at = 12;
    let mut vp8x = None;
    while let Some(header) = data.get(at..at + 8) {
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let end = at + 8 + size + (size & 1);
        let chunk = data
            .get(at..end.min(data.len()))
            .ok_or("Truncated WebP file")?;
        match &header[..4] {
            b"EXIF" | b"XMP " => {}
            id => {
                if id == b"VP8X" {
                    vp8x = Some(out.len() + 8);
                }
                out.extend_from_slice(chunk);
            }
        }
        at = end;
    }
    if let Some(flags) = vp8x {
        out[flags] &= !0x0C;
        if rotation != 1 {
            let exif = orientation_only(rotation);
            out.extend_from_slice(b"EXIF");
            out.extend_from_slice(&(exif.len() as u32).to_le_bytes());
            out.extend_from_slice(&exif);
            out[flags] |= 0x08;
        }
    }
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}

fn position(data: &[u8], needle: &[u8]) -> Option<usize> {
    data.windows(needle.len()).position(|w| w == needle)
}

/// HEIF items are located by byte offset, so blank the metadata in place
/// instead of removing it.
fn heic(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = data.to_vec();
    if let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(data)) {
        let block = exif.buf();
        let at = position(data, block).ok_or("This HEIC stores EXIF in pieces")?;
        out[at..at + block.len()].fill(0);
    }
    while let Some(start) = position(&out, b"<x:xmpmeta") {
        let end = position(&out[start..], b"</x:xmpmeta>").ok_or("Unterminated XMP")?;
        out[start..start + end + 12].fill(b' ');
    }
    Ok(out)
}

pub fn image(input: &Path, opts: &TrimOptions) -> Result<(PathBuf, Option<String>), String> {
    let data = fs::read(input).map_err(|e| e.to_string())?;
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut note = None;
    let bytes = if crate::photo::is_heif(input) {
        heic(&data)?
    } else if data.starts_with(&[0xFF, 0xD8]) {
        jpeg(&data)?
    } else if data.starts_with(b"\x89PNG") {
        png(&data)?
    } else if data.starts_with(b"RIFF") {
        webp(&data)?
    } else if data.starts_with(b"BM") {
        note = Some("BMP holds no metadata".into());
        data
    } else {
        // TIFF tags are woven through the file; rewrite it losslessly.
        let reader = image::ImageReader::new(Cursor::new(&data))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let image = reader.decode().map_err(|e| e.to_string())?;
        note = Some("TIFF rewritten losslessly".into());
        crate::photo::encode(&image, image::ImageFormat::Tiff, 100)?
    };
    let output = reserve_output(input, opts.output_dir.as_deref(), &ext)?;
    if let Err(e) = fs::write(&output, bytes) {
        let _ = fs::remove_file(&output);
        return Err(e.to_string());
    }
    Ok((output, note))
}
