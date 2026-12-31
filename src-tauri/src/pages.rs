//! PDF page tools: keep, reorder and delete pages, split a file, or join several.
//! A page that is left out is removed from the new file, not just hidden.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use lopdf::content::Content;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use serde::Deserialize;

use crate::options::reserve_named;
use crate::pdf;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PageJob {
    /// A list such as `3, 1-2, 8`: those pages, in that order.
    Pages { path: PathBuf, pages: String },
    /// One file for every `every` pages.
    Split { path: PathBuf, every: usize },
    /// All the files, in the order given.
    Merge { paths: Vec<PathBuf> },
}

const MAX_PARTS: usize = 500;
/// Page settings a page may inherit from the tree above it.
const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];
/// Document-wide data that names, quotes or points at individual pages.
const PAGE_BOUND: [&[u8]; 8] = [
    b"Outlines",
    b"Names",
    b"Dests",
    b"OpenAction",
    b"StructTreeRoot",
    b"MarkInfo",
    b"PageLabels",
    b"Threads",
];

/// `"3, 1-2"` to `[3, 1, 2]`, checked against the number of pages.
pub fn parse_pages(text: &str, count: usize) -> Result<Vec<u32>, String> {
    let page = |s: &str| {
        let n: usize = s
            .trim()
            .parse()
            .map_err(|_| format!("\"{}\" is not a page number", s.trim()))?;
        if n == 0 || n > count {
            return Err(format!("There is no page {n}; this file has {count}"));
        }
        Ok(n as u32)
    };
    let mut out = Vec::new();
    for part in text.split(',').filter(|p| !p.trim().is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (page(a)?, page(b)?);
                if a <= b {
                    out.extend(a..=b);
                } else {
                    out.extend((b..=a).rev());
                }
            }
            None => out.push(page(part)?),
        }
        if out.len() > 10_000 {
            return Err("That is too many pages".into());
        }
    }
    if out.is_empty() {
        return Err("Type the pages to keep, for example 1-3, 5".into());
    }
    Ok(out)
}

/// Write inherited settings onto the page itself, so it can be moved.
fn flatten(doc: &mut Document, page: ObjectId) {
    let mut found = Vec::new();
    for key in INHERITED {
        let mut at = page;
        for _ in 0..64 {
            let Ok(dict) = doc.get_dictionary(at) else {
                break;
            };
            if let Ok(value) = dict.get(key) {
                found.push((key, value.clone()));
                break;
            }
            match dict.get(b"Parent").and_then(Object::as_reference) {
                Ok(parent) => at = parent,
                Err(_) => break,
            }
        }
    }
    if let Ok(dict) = doc.get_dictionary_mut(page) {
        for (key, value) in found {
            dict.set(key, value);
        }
    }
}

fn resolved_dict(doc: &Document, object: &Object) -> Option<Dictionary> {
    doc.dereference(object).ok()?.1.as_dict().ok().cloned()
}

/// Pages often share one list of pictures. Give this page its own, holding only
/// what it draws, so pictures from removed pages do not stay in the file.
fn trim_resources(doc: &mut Document, page: ObjectId) {
    let Ok(dict) = doc.get_dictionary(page) else {
        return;
    };
    let Some(mut resources) = dict
        .get(b"Resources")
        .ok()
        .and_then(|r| resolved_dict(doc, r))
    else {
        return;
    };
    let Some(xobjects) = resources
        .get(b"XObject")
        .ok()
        .and_then(|x| resolved_dict(doc, x))
    else {
        return;
    };
    // A form without its own list borrows the page's, so leave everything then.
    let borrows = xobjects.iter().any(|(_, value)| {
        doc.dereference(value)
            .ok()
            .and_then(|(_, o)| o.as_stream().ok())
            .is_some_and(|s| {
                s.dict
                    .get(b"Subtype")
                    .and_then(Object::as_name)
                    .is_ok_and(|n| n == b"Form")
                    && !s.dict.has(b"Resources")
            })
    });
    let Ok(content) = Content::decode(&doc.get_page_content(page)) else {
        return;
    };
    if borrows {
        return;
    }
    let drawn: HashSet<&[u8]> = content
        .operations
        .iter()
        .filter(|op| op.operator == "Do")
        .filter_map(|op| op.operands.first()?.as_name().ok())
        .collect();
    let mut kept = Dictionary::new();
    for (name, value) in xobjects.iter() {
        if drawn.contains(name.as_slice()) {
            kept.set(name.clone(), value.clone());
        }
    }
    resources.set("XObject", kept);
    if let Ok(dict) = doc.get_dictionary_mut(page) {
        dict.set("Resources", resources);
    }
}

fn root_of_pages(doc: &Document) -> Result<ObjectId, String> {
    doc.catalog()
        .and_then(|c| c.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|e| format!("Cannot read this PDF's pages: {e}"))
}

/// Keep exactly `wanted` (numbered from 1), in that order. Returns a remark when
/// something could not be carried over.
fn select(doc: &mut Document, wanted: &[u32]) -> Result<Option<String>, String> {
    let pages = doc.get_pages();
    let root = root_of_pages(doc)?;
    for &id in pages.values() {
        flatten(doc, id);
    }
    let mut used = HashSet::new();
    let mut kids = Vec::with_capacity(wanted.len());
    for number in wanted {
        let &id = pages.get(number).ok_or("Page out of range")?;
        // A page asked for twice needs a copy of its own.
        let id = if used.insert(id) {
            id
        } else {
            let copy = doc.get_object(id).map_err(|e| e.to_string())?.clone();
            doc.add_object(copy)
        };
        kids.push(id);
    }
    let dropped: Vec<ObjectId> = pages
        .values()
        .copied()
        .filter(|id| !used.contains(id))
        .collect();

    let mut note = None;
    if !dropped.is_empty() {
        let catalog = doc.catalog_mut().map_err(|e| e.to_string())?;
        // A form's field list would keep the values typed on removed pages.
        if catalog.remove(b"AcroForm").is_some() {
            note = Some("Form fields can no longer be edited".to_string());
        }
        for key in PAGE_BOUND {
            catalog.remove(key);
        }
    }
    for id in &dropped {
        doc.objects.remove(id);
    }
    for &id in &kids {
        if let Ok(page) = doc.get_dictionary_mut(id) {
            page.set("Parent", root);
            page.remove(b"B");
            page.remove(b"StructParents");
        }
        if !dropped.is_empty() {
            trim_resources(doc, id);
        }
    }
    let tree = doc.get_dictionary_mut(root).map_err(|e| e.to_string())?;
    // Each page now has its own copy; a shared list here would keep everything.
    for key in INHERITED {
        tree.remove(key);
    }
    tree.set("Count", kids.len() as i64);
    tree.set(
        "Kids",
        kids.into_iter().map(Object::Reference).collect::<Vec<_>>(),
    );
    Ok(note)
}

fn save(
    mut doc: Document,
    source: &Path,
    out: Option<&str>,
    kind: &str,
    strip: bool,
) -> Result<PathBuf, String> {
    if strip {
        pdf::strip(&mut doc);
    }
    doc.prune_objects();
    doc.compress();
    let mut bytes = Vec::new();
    doc.save_modern(&mut bytes).map_err(|e| e.to_string())?;
    let output = reserve_named(source, out, kind, "pdf")?;
    if let Err(e) = fs::write(&output, bytes) {
        let _ = fs::remove_file(&output);
        return Err(e.to_string());
    }
    Ok(output)
}

fn merge(paths: &[PathBuf]) -> Result<(Document, bool), String> {
    let mut all = Document::with_version("1.7");
    let mut kids = Vec::new();
    let mut lost = false;
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut doc = pdf::load(path).map_err(|e| format!("{name}: {e}"))?;
        lost |= doc.catalog().is_ok_and(|c| {
            c.has(b"Outlines") || c.has(b"AcroForm") || c.has(b"Names") || pdf::is_signed(&doc)
        });
        for id in doc.get_pages().into_values() {
            flatten(&mut doc, id);
        }
        doc.renumber_objects_with(all.max_id + 1);
        kids.extend(doc.get_pages().into_values());
        all.max_id = doc.max_id;
        all.objects.extend(std::mem::take(&mut doc.objects));
    }
    let root = all.new_object_id();
    for &id in &kids {
        if let Ok(page) = all.get_dictionary_mut(id) {
            page.set("Parent", root);
            page.remove(b"B");
            page.remove(b"StructParents");
        }
    }
    let count = kids.len() as i64;
    let kids: Vec<Object> = kids.into_iter().map(Object::Reference).collect();
    all.objects.insert(
        root,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = all.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    all.trailer.set("Root", catalog);
    Ok((all, lost))
}

/// Run a page job and return the new files, with a remark if there is one.
pub fn run(
    job: &PageJob,
    out: Option<&str>,
    strip: bool,
) -> Result<(Vec<PathBuf>, Option<String>), String> {
    match job {
        PageJob::Pages { path, pages } => {
            let mut doc = pdf::load(path)?;
            let wanted = parse_pages(pages, doc.get_pages().len())?;
            let signed = pdf::is_signed(&doc);
            let mut note = select(&mut doc, &wanted)?;
            if signed {
                note = Some("The digital signature is no longer valid".into());
            }
            Ok((vec![save(doc, path, out, "pages", strip)?], note))
        }
        PageJob::Split { path, every } => {
            let doc = pdf::load(path)?;
            let count = doc.get_pages().len();
            if *every == 0 || *every >= count {
                return Err(format!(
                    "Choose fewer pages per file than the {count} this PDF has"
                ));
            }
            if count.div_ceil(*every) > MAX_PARTS {
                return Err(format!("That would make more than {MAX_PARTS} files"));
            }
            let numbers: Vec<u32> = (1..=count as u32).collect();
            let mut made: Vec<PathBuf> = Vec::new();
            let mut remarks = HashMap::new();
            for part in numbers.chunks(*every) {
                let mut piece = doc.clone();
                let result = select(&mut piece, part).and_then(|note| {
                    remarks.extend(note.map(|n| (n, ())));
                    save(piece, path, out, "part", strip)
                });
                match result {
                    Ok(file) => made.push(file),
                    Err(e) => {
                        // Half a split is worse than none.
                        made.iter().for_each(|f| {
                            let _ = fs::remove_file(f);
                        });
                        return Err(e);
                    }
                }
            }
            Ok((made, remarks.into_keys().next()))
        }
        PageJob::Merge { paths } => {
            if paths.len() < 2 {
                return Err("Add at least two PDFs to join".into());
            }
            let (doc, lost) = merge(paths)?;
            let note = lost.then(|| "Bookmarks, forms and signatures were not kept".to_string());
            Ok((vec![save(doc, &paths[0], out, "merged", strip)?], note))
        }
    }
}
