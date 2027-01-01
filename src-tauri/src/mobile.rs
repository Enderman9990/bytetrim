//! The Android app: pictures and PDFs, from the phone's file picker and back.
//!
//! Android hands apps no ordinary paths, so a picked file is copied into the
//! app's cache, processed there, and written out where the person chooses.

use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use tauri::{AppHandle, Manager};
use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};
use tokio_util::sync::CancellationToken;

use crate::options::TrimOptions;
use crate::probe::{self, Kind};
use crate::{hidden, job, settings};

const NO_VIDEO: &str = "Video and audio are not in the Android version yet";

fn work_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("work"))
}

/// A folder of its own for each file, so equal names never collide.
fn fresh_dir(app: &AppHandle) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = work_dir(app)?.join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Only files this app put in its own cache are read or copied out.
fn ours(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    let root = work_dir(app)?.canonicalize().map_err(|e| e.to_string())?;
    let path = Path::new(path).canonicalize().map_err(|e| e.to_string())?;
    if path.starts_with(root) {
        Ok(path)
    } else {
        Err("That file is not one ByteTrim opened".into())
    }
}

fn still_kind(path: &Path) -> Result<Kind, String> {
    match probe::kind_of(path) {
        Some(kind @ (Kind::Image | Kind::Pdf)) => Ok(kind),
        Some(_) => Err(NO_VIDEO.into()),
        None => Err("Unsupported file type".into()),
    }
}

#[tauri::command]
async fn import_file(
    app: AppHandle,
    name: String,
    data: String,
) -> Result<probe::FileInfo, String> {
    let name = Path::new(&name)
        .file_name()
        .ok_or("The file has no name")?
        .to_owned();
    still_kind(Path::new(&name))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| e.to_string())?;
    let path = fresh_dir(&app)?.join(name);
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(probe::inspect(&path, Err(&NO_VIDEO.to_string())).await)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Shrunk {
    output_path: String,
    output_size: u64,
    output_size_label: String,
    savings_percent: f64,
    note: Option<String>,
}

#[tauri::command]
async fn shrink(app: AppHandle, path: String, options: TrimOptions) -> Result<Shrunk, String> {
    let input = ours(&app, &path)?;
    let kind = still_kind(&input)?;
    let options = TrimOptions {
        output_dir: Some(fresh_dir(&app)?.display().to_string()),
        ..options
    };
    let before = fs::metadata(&input).map_err(|e| e.to_string())?.len();
    let (output, note) = job::run(
        Err(&NO_VIDEO.to_string()),
        &input,
        kind,
        &options,
        &CancellationToken::new(),
        &|_, _| {},
    )
    .await?;
    let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
    Ok(Shrunk {
        output_path: output.display().to_string(),
        output_size: size,
        output_size_label: probe::format_size(size),
        savings_percent: (1.0 - size as f64 / before.max(1) as f64) * 100.0,
        note,
    })
}

#[tauri::command]
async fn hidden_data(app: AppHandle, path: String) -> Result<Vec<hidden::Detail>, String> {
    let path = ours(&app, &path)?;
    let kind = still_kind(&path)?;
    hidden::read(&path, kind, Err(&NO_VIDEO.to_string())).await
}

/// Write a result to the place picked in Android's save screen.
#[tauri::command]
async fn save_file(app: AppHandle, path: String, destination: String) -> Result<(), String> {
    let mut from = fs::File::open(ours(&app, &path)?).map_err(|e| e.to_string())?;
    let mut options = OpenOptions::new();
    options.write(true).truncate(true);
    let destination = FilePath::from_str(&destination).map_err(|e| e.to_string())?;
    let mut to = app
        .fs()
        .open(destination, options)
        .map_err(|e| e.to_string())?;
    std::io::copy(&mut from, &mut to).map_err(|e| e.to_string())?;
    Ok(())
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

#[tauri::command]
fn load_settings(app: AppHandle) -> Result<String, String> {
    Ok(settings::load(&settings_file(&app)?))
}

#[tauri::command]
fn save_settings(app: AppHandle, json: String) -> Result<(), String> {
    settings::save(&settings_file(&app)?, &json)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            // Copies from the last session are no longer needed.
            if let Ok(dir) = work_dir(app.handle()) {
                let _ = fs::remove_dir_all(dir);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            import_file,
            shrink,
            hidden_data,
            save_file,
            load_settings,
            save_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running ByteTrim");
}
