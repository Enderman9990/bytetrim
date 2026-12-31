//! PDF cleaning and compression with `lopdf`: drop document information and
//! XMP metadata, deflate raw streams, and re-encode or downsample JPEG images.

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageFormat};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::options::{reserve_output, Mode, TrimOptions};

pub struct PdfInfo {
    pub pages: usize,
    pub tags: Vec<String>,
}

pub(crate) fn load(path: &Path) -> Result<Document, String> {
    let doc = Document::load(path).map_err(|e| format!("Cannot read this PDF: {e}"))?;
    if doc.is_encrypted() || doc.was_encrypted() {
        return Err("Password-protected PDFs are not supported".into());
    }
    Ok(doc)
}

fn info_dict(doc: &Document) -> Option<&Dictionary> {
    match doc.trailer.get(b"Info").ok()? {
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

pub fn inspect(path: &Path) -> Result<PdfInfo, String> {
    let doc = load(path)?;
    let mut tags = Vec::new();
    if let Some(info) = info_dict(&doc) {
        for (key, label) in [
            (&b"Author"[..], "Author"),
            (b"Title", "Title"),
            (b"Creator", "Creator app"),
            (b"Producer", "Producer"),
            (b"CreationDate", "Date"),
        ] {
            if info.has(key) {
                tags.push(label.to_string());
            }
        }
    }
    if doc.catalog().is_ok_and(|c| c.has(b"Metadata")) {
        tags.push("XMP".into());
    }
    Ok(PdfInfo {
        pages: doc.get_pages().len(),
        tags,
    })
}

pub(crate) fn strip(doc: &mut Document) {
    doc.trailer.remove(b"Info");
    let clean = |dict: &mut Dictionary| {
        dict.remove(b"Metadata");
        dict.remove(b"PieceInfo");
        dict.remove(b"LastModified");
    };
    for object in doc.objects.values_mut() {
        match object {
            Object::Dictionary(dict) => clean(dict),
            Object::Stream(stream) => clean(&mut stream.dict),
            _ => {}
        }
    }
}

/// Colour components of an image stream we know how to rewrite safely.
fn components(doc: &Document, stream: &Stream) -> Option<u8> {
    let space = stream.dict.get(b"ColorSpace").ok()?;
    let space = doc.dereference(space).ok()?.1;
    match space {
        Object::Name(n) if n == b"DeviceRGB" => Some(3),
        Object::Name(n) if n == b"DeviceGray" => Some(1),
        Object::Array(a) if a.first()?.as_name().ok()? == b"ICCBased" => {
            let profile = doc.dereference(a.get(1)?).ok()?.1.as_stream().ok()?;
            u8::try_from(profile.dict.get(b"N").ok()?.as_i64().ok()?).ok()
        }
        _ => None,
    }
}

fn is_plain_jpeg(stream: &Stream) -> bool {
    let is_image = stream
        .dict
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|n| n == b"Image");
    // Only a lone DCTDecode filter: `content` is then a complete JPEG file.
    let dct = match stream.dict.get(b"Filter") {
        Ok(Object::Name(n)) => n == b"DCTDecode",
        Ok(Object::Array(a)) => a.len() == 1 && a[0].as_name().is_ok_and(|n| n == b"DCTDecode"),
        _ => false,
    };
    // Colour-key masks compare exact sample values, which lossy coding changes.
    let color_key = matches!(stream.dict.get(b"Mask"), Ok(Object::Array(_)));
    is_image && dct && !color_key
}

type Xobjects = HashMap<Vec<u8>, ObjectId>;
/// Largest size each image is drawn at, in points (1/72 inch).
type Placements = HashMap<ObjectId, (f64, f64)>;

fn add_xobjects(doc: &Document, resources: &Dictionary, names: &mut Xobjects) {
    let found = resources
        .get(b"XObject")
        .and_then(|x| doc.dereference(x))
        .and_then(|(_, x)| x.as_dict());
    if let Ok(dict) = found {
        for (name, value) in dict.iter() {
            if let Ok(id) = value.as_reference() {
                names.entry(name.clone()).or_insert(id);
            }
        }
    }
}

/// The 2x2 part of a PDF matrix `[a b c d e f]`; translation is irrelevant here.
fn linear(operands: &[Object]) -> Option<[f64; 4]> {
    let mut m = [0.0; 4];
    for (slot, value) in m.iter_mut().zip(operands.get(..4)?) {
        *slot = f64::from(value.as_float().ok()?);
    }
    Some(m)
}

fn concat(m: [f64; 4], ctm: [f64; 4]) -> [f64; 4] {
    [
        m[0] * ctm[0] + m[1] * ctm[2],
        m[0] * ctm[1] + m[1] * ctm[3],
        m[2] * ctm[0] + m[3] * ctm[2],
        m[2] * ctm[1] + m[3] * ctm[3],
    ]
}

/// Follow the drawing operators to learn how large every image appears.
fn walk(
    doc: &Document,
    content: &[u8],
    names: &Xobjects,
    mut ctm: [f64; 4],
    depth: u8,
    out: &mut Placements,
) {
    let Ok(content) = Content::decode(content) else {
        return;
    };
    let mut stack = Vec::new();
    for op in content.operations {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => ctm = stack.pop().unwrap_or(ctm),
            "cm" => {
                if let Some(m) = linear(&op.operands) {
                    ctm = concat(m, ctm);
                }
            }
            "Do" => {
                let id = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| names.get(n));
                let Some(&id) = id else { continue };
                let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) else {
                    continue;
                };
                if stream
                    .dict
                    .get(b"Subtype")
                    .and_then(Object::as_name)
                    .is_ok_and(|n| n == b"Form")
                {
                    if depth == 0 {
                        continue;
                    }
                    let matrix = stream
                        .dict
                        .get(b"Matrix")
                        .and_then(Object::as_array)
                        .ok()
                        .and_then(|a| linear(a))
                        .unwrap_or([1.0, 0.0, 0.0, 1.0]);
                    let mut inner = Xobjects::new();
                    if let Ok((_, r)) = stream
                        .dict
                        .get(b"Resources")
                        .and_then(|r| doc.dereference(r))
                    {
                        if let Ok(dict) = r.as_dict() {
                            add_xobjects(doc, dict, &mut inner);
                        }
                    }
                    let data = stream
                        .decompressed_content()
                        .unwrap_or_else(|_| stream.content.clone());
                    let names = if inner.is_empty() { names } else { &inner };
                    walk(doc, &data, names, concat(matrix, ctm), depth - 1, out);
                } else {
                    let size = out.entry(id).or_insert((0.0, 0.0));
                    size.0 = size.0.max(ctm[0].hypot(ctm[1]));
                    size.1 = size.1.max(ctm[2].hypot(ctm[3]));
                }
            }
            _ => {}
        }
    }
}

fn placements(doc: &Document) -> Placements {
    let mut out = Placements::new();
    for page in doc.get_pages().into_values() {
        let mut names = Xobjects::new();
        if let Ok((direct, inherited)) = doc.get_page_resources(page) {
            let inherited = inherited
                .iter()
                .filter_map(|&id| doc.get_dictionary(id).ok());
            for resources in direct.into_iter().chain(inherited) {
                add_xobjects(doc, resources, &mut names);
            }
        }
        let content = doc.get_page_content(page);
        walk(doc, &content, &names, [1.0, 0.0, 0.0, 1.0], 4, &mut out);
    }
    out
}

/// A matted soft mask ties the image to its exact pixels and colour model.
fn is_matted(doc: &Document, stream: &Stream) -> bool {
    stream
        .dict
        .get(b"SMask")
        .and_then(|m| doc.dereference(m))
        .and_then(|(_, m)| m.as_stream())
        .is_ok_and(|m| m.dict.has(b"Matte"))
}

struct Rewritten {
    data: Vec<u8>,
    width: u32,
    height: u32,
    gray: bool,
}

/// Re-encode an image; `None` unless the result is safe and worth having.
fn rewrite(
    doc: &Document,
    stream: &Stream,
    placed: Option<&(f64, f64)>,
    opts: &TrimOptions,
) -> Option<Rewritten> {
    let expected = components(doc, stream)?;
    let decoder = image::ImageReader::with_format(Cursor::new(&stream.content), ImageFormat::Jpeg)
        .into_decoder()
        .ok()?;
    let matches_space = match decoder.original_color_type() {
        ExtendedColorType::Rgb8 => expected == 3,
        ExtendedColorType::L8 => expected == 1,
        // CMYK would be converted to RGB behind the PDF's back.
        _ => false,
    };
    if !matches_space {
        return None;
    }
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    let fixed = is_matted(doc, stream);

    if let (Some(dpi), Some(&(w, h)), false) = (opts.pdf_dpi, placed, fixed) {
        // Keep enough pixels for whichever axis is stretched the most.
        let needed_w = w / 72.0 * f64::from(dpi);
        let needed_h = h / 72.0 * f64::from(dpi);
        let factor = (needed_w / f64::from(img.width())).max(needed_h / f64::from(img.height()));
        // Resampling for a few percent only softens the picture.
        if factor > 0.0 && factor < 0.9 {
            let size = |v: u32| ((f64::from(v) * factor).round() as u32).max(1);
            img = img.resize_exact(size(img.width()), size(img.height()), FilterType::Lanczos3);
        }
    }

    // A Decode array lists a range per component, so it pins the colour model.
    let gray = opts.pdf_grayscale && expected == 3 && !fixed && !stream.dict.has(b"Decode");
    if gray {
        img = DynamicImage::ImageLuma8(img.to_luma8());
    }
    let quality = opts.pdf_quality.clamp(1, 100);
    let data = crate::photo::encode(&img, ImageFormat::Jpeg, quality).ok()?;
    (gray || data.len() < stream.content.len()).then_some(Rewritten {
        data,
        width: img.width(),
        height: img.height(),
        gray,
    })
}

pub(crate) fn is_signed(doc: &Document) -> bool {
    doc.objects.values().any(|o| {
        o.as_dict()
            .and_then(|d| d.get(b"Type"))
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"Sig")
    })
}

/// Steps tried in turn when a PDF is still over the size limit: JPEG quality, DPI.
const STEPS: [(u8, u32); 6] = [
    (75, 200),
    (65, 150),
    (55, 120),
    (45, 96),
    (38, 72),
    (30, 50),
];

pub fn process(input: &Path, opts: &TrimOptions) -> Result<(PathBuf, Option<String>), String> {
    let (mut bytes, signed) = build(input, opts)?;
    let mut note = None;
    if let (Mode::Target, Ok(cap)) = (opts.mode, crate::video::target_bytes(opts.target_mb)) {
        for (quality, dpi) in STEPS {
            if bytes.len() as u64 <= cap {
                break;
            }
            // Never better than what was asked for.
            let harder = TrimOptions {
                pdf_quality: opts.pdf_quality.min(quality),
                pdf_dpi: Some(opts.pdf_dpi.map_or(dpi, |d| d.min(dpi))),
                ..opts.clone()
            };
            let (attempt, _) = build(input, &harder)?;
            if attempt.len() < bytes.len() {
                bytes = attempt;
                note = Some("Pictures reduced to fit".to_string());
            }
        }
        if bytes.len() as u64 > cap {
            note = Some("Could not get under the size limit".into());
        }
    }
    let output = reserve_output(input, opts.output_dir.as_deref(), "pdf")?;
    if let Err(e) = fs::write(&output, bytes) {
        let _ = fs::remove_file(&output);
        return Err(e.to_string());
    }
    let note = if signed {
        Some("The digital signature is no longer valid".to_string())
    } else {
        note
    };
    Ok((output, note))
}

/// One pass over the document with these settings.
fn build(input: &Path, opts: &TrimOptions) -> Result<(Vec<u8>, bool), String> {
    let mut doc = load(input)?;
    let signed = is_signed(&doc);

    let lossless = opts.mode == Mode::Strip;
    if opts.strip_metadata || lossless {
        strip(&mut doc);
    }

    let placed = if opts.pdf_dpi.is_some() {
        placements(&doc)
    } else {
        Placements::new()
    };
    let replacements: Vec<_> = doc
        .objects
        .iter()
        .filter_map(|(id, object)| {
            let stream = object.as_stream().ok()?;
            if !is_plain_jpeg(stream) {
                return None;
            }
            if lossless {
                // Photos keep their own EXIF inside the PDF.
                let data = crate::strip::jpeg(&stream.content).ok()?;
                let dict = &stream.dict;
                return Some((
                    *id,
                    Rewritten {
                        data,
                        width: u32::try_from(dict.get(b"Width").ok()?.as_i64().ok()?).ok()?,
                        height: u32::try_from(dict.get(b"Height").ok()?.as_i64().ok()?).ok()?,
                        gray: false,
                    },
                ));
            }
            Some((*id, rewrite(&doc, stream, placed.get(id), opts)?))
        })
        .collect();
    for (id, image) in replacements {
        if let Ok(Object::Stream(stream)) = doc.get_object_mut(id) {
            stream.dict.set("Width", i64::from(image.width));
            stream.dict.set("Height", i64::from(image.height));
            if image.gray {
                stream.dict.set("ColorSpace", "DeviceGray");
            }
            stream.set_content(image.data);
        }
    }

    doc.prune_objects();
    doc.compress();

    let mut bytes = Vec::new();
    doc.save_modern(&mut bytes).map_err(|e| e.to_string())?;
    Ok((bytes, signed))
}
