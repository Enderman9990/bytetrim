//! ByteTrim backend: Tauri commands over the compression modules.

mod ffmpeg;
mod install;
mod job;
mod options;
mod pdf;
mod photo;
mod preview;
mod probe;
mod settings;
mod share;
mod shortcut;
mod strip;
mod update;
mod video;
mod window;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow};
use tokio_util::sync::CancellationToken;

use options::TrimOptions;

#[derive(Default)]
struct Jobs(Mutex<HashMap<String, CancellationToken>>);

#[derive(Clone, Serialize)]
struct ProgressEvent<'a> {
    id: &'a str,
    percent: f64,
    stage: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrimResult {
    output_path: String,
    output_size: u64,
    output_size_label: String,
    /// Positive when the output is smaller than the input.
    savings_percent: f64,
    note: Option<String>,
}

#[tauri::command]
async fn ffmpeg_status(custom_path: Option<String>) -> ffmpeg::FfmpegStatus {
    ffmpeg::status(custom_path.as_deref()).await
}

#[tauri::command]
async fn inspect_files(
    paths: Vec<String>,
    custom_path: Option<String>,
) -> Result<Vec<probe::FileInfo>, String> {
    let files = tauri::async_runtime::spawn_blocking(move || probe::collect(&paths))
        .await
        .map_err(|e| e.to_string())?;
    let tools = ffmpeg::resolve(custom_path.as_deref());
    let mut infos = Vec::with_capacity(files.len());
    for file in files {
        infos.push(probe::inspect(&file, tools.as_ref()).await);
    }
    Ok(infos)
}

#[tauri::command]
async fn trim_file(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    id: String,
    path: String,
    options: TrimOptions,
    custom_path: Option<String>,
) -> Result<TrimResult, String> {
    let input = PathBuf::from(&path);
    let kind = probe::kind_of(&input).ok_or("Unsupported file type")?;
    let input_size = fs::metadata(&input).map_err(|e| e.to_string())?.len();

    let cancel = CancellationToken::new();
    jobs.0.lock().unwrap().insert(id.clone(), cancel.clone());

    let emit = |percent: f64, stage: &str| {
        let _ = app.emit(
            "trim-progress",
            ProgressEvent {
                id: &id,
                percent,
                stage,
            },
        );
    };
    emit(0.0, "Starting");

    let tools = ffmpeg::resolve(custom_path.as_deref());
    let result = job::run(tools.as_ref(), &input, kind, &options, &cancel, &emit).await;
    jobs.0.lock().unwrap().remove(&id);

    let (output, note) = result?;
    let output_size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
    emit(100.0, "Done");
    Ok(TrimResult {
        output_path: output.display().to_string(),
        output_size,
        output_size_label: probe::format_size(output_size),
        savings_percent: (1.0 - output_size as f64 / input_size.max(1) as f64) * 100.0,
        note,
    })
}

#[tauri::command]
async fn preview_file(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    id: String,
    path: String,
    options: TrimOptions,
    custom_path: Option<String>,
    start: Option<f64>,
) -> Result<preview::Preview, String> {
    let tools = ffmpeg::resolve(custom_path.as_deref())?;
    let cancel = CancellationToken::new();
    jobs.0.lock().unwrap().insert(id.clone(), cancel.clone());
    let emit = |percent: f64, stage: &str| {
        let _ = app.emit(
            "preview-progress",
            ProgressEvent {
                id: &id,
                percent,
                stage,
            },
        );
    };
    let input = PathBuf::from(&path);
    let result = preview::make(&tools, &input, &options, start, &cancel, &emit).await;
    jobs.0.lock().unwrap().remove(&id);
    result
}

/// The bytes of one side of a preview, for the player.
#[tauri::command]
async fn preview_video(preview: u64, which: String) -> Result<tauri::ipc::Response, String> {
    let file = preview::file(preview, &which)?;
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// For systems whose web view cannot play the preview.
#[tauri::command]
fn open_preview(preview: u64, which: String) -> Result<(), String> {
    let file = preview::file(preview, &which)?;
    tauri_plugin_opener::open_path(file, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn close_preview() {
    preview::clear();
}

#[derive(Clone, Serialize)]
struct ToolProgress {
    name: &'static str,
    percent: f64,
}

/// One install at a time, however often the UI asks.
#[derive(Default)]
struct Installing(tokio::sync::Mutex<()>);

/// Download whatever is not already on this computer.
#[tauri::command]
async fn install_tools(app: AppHandle, installing: State<'_, Installing>) -> Result<(), String> {
    let _guard = installing.0.lock().await;
    let dir = ffmpeg::MANAGED_DIR
        .get()
        .ok_or("No folder to install into")?;
    tauri::async_runtime::spawn_blocking(move || {
        let fetch = |tool, name: &'static str| {
            install::download(tool, dir, &|percent| {
                let _ = app.emit("tool-progress", ToolProgress { name, percent });
            })
        };
        if ffmpeg::resolve(None).is_err() {
            fetch(install::Tool::Ffmpeg, "FFmpeg")?;
        }
        if ffmpeg::find("cloudflared").is_none() {
            fetch(install::Tool::Cloudflared, "cloudflared")?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The running share; dropping it stops both the server and the tunnel.
struct Share {
    _server: share::Server,
    _tunnel: Option<tokio::process::Child>,
}

#[derive(Default)]
struct Sharing(tokio::sync::Mutex<Option<Share>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShareLinks {
    local_url: String,
    public_url: Option<String>,
    error: Option<String>,
}

#[tauri::command]
async fn start_share(
    sharing: State<'_, Sharing>,
    paths: Vec<String>,
) -> Result<ShareLinks, String> {
    let mut current = sharing.0.lock().await;
    *current = None;
    let server = share::serve(paths.into_iter().map(PathBuf::from).collect()).await?;
    let tunnel = match ffmpeg::find("cloudflared") {
        Some(program) => share::tunnel(&program, server.port).await,
        None => Err("cloudflared is not installed yet".into()),
    };
    let path = server.url.splitn(4, '/').nth(3).unwrap_or("");
    let (public_url, child, error) = match tunnel {
        Ok((base, child)) => (Some(format!("{base}/{path}")), Some(child), None),
        Err(e) => (None, None, Some(e)),
    };
    let links = ShareLinks {
        local_url: server.url.clone(),
        public_url,
        error,
    };
    *current = Some(Share {
        _server: server,
        _tunnel: child,
    });
    Ok(links)
}

#[tauri::command]
async fn stop_share(sharing: State<'_, Sharing>) -> Result<(), String> {
    *sharing.0.lock().await = None;
    Ok(())
}

#[derive(Serialize)]
struct Updated {
    version: String,
}

/// Install a newer release if there is one. The UI shows progress and restarts.
#[tauri::command]
async fn update_app(app: AppHandle) -> Result<Option<Updated>, String> {
    // A development build must never overwrite itself with a release.
    if cfg!(debug_assertions) {
        return Ok(None);
    }
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(target) = update::current_target() else {
            return Ok(None);
        };
        let Some(release) = update::check(&current, &target)? else {
            return Ok(None);
        };
        let _ = app.emit("update-found", &release.version);
        update::apply(&release, &target, &|percent| {
            let _ = app.emit(
                "tool-progress",
                ToolProgress {
                    name: "update",
                    percent,
                },
            );
        })?;
        Ok(Some(Updated {
            version: release.version,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn restart_app(app: AppHandle) {
    // Through the event loop, so the single-instance lock is released first.
    app.request_restart();
}

#[tauri::command]
fn close_to_tray(app: AppHandle) -> Result<(), String> {
    window::hide(&app).map_err(|e| format!("Cannot close to the tray: {e}"))
}

#[tauri::command]
fn exit_app(app: AppHandle) {
    app.exit(0);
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

#[tauri::command]
fn cancel_job(jobs: State<'_, Jobs>, id: String) {
    if let Some(token) = jobs.0.lock().unwrap().get(&id) {
        token.cancel();
    }
}

/// Shrink the start-up window on displays too small for its configured size.
fn fit_to_display(window: &WebviewWindow) -> tauri::Result<()> {
    let Some(monitor) = window.current_monitor()? else {
        return Ok(());
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area().size.to_logical::<f64>(scale);
    let size = window.inner_size()?.to_logical::<f64>(scale);
    // Leave room for the title bar and window borders.
    let fitted = LogicalSize::new(
        size.width.min(area.width - 16.0),
        size.height.min(area.height - 48.0),
    );
    if fitted.width < size.width || fitted.height < size.height {
        window.set_size(fitted)?;
        window.center()?;
    }
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        // First, so a second launch only brings this window back.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::show(app)
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Jobs::default())
        .manage(Installing::default())
        .manage(Sharing::default())
        .on_window_event(|window, event| {
            // The UI asks whether to exit or keep running in the tray.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.emit("close-requested", ());
            }
        })
        .setup(|app| {
            if std::env::var_os("BYTETRIM_SMOKE_TRAY").is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let result = window::self_test(&handle);
                    match &result {
                        Ok(()) => println!("Tray check passed"),
                        Err(e) => eprintln!("Tray check failed: {e}"),
                    }
                    std::process::exit(i32::from(result.is_err()));
                });
                return Ok(());
            }
            if let Ok(dir) = app.path().app_local_data_dir() {
                let _ = ffmpeg::MANAGED_DIR.set(dir.join("bin"));
                update::cleanup();
                if let (false, Ok(desktop)) = (cfg!(debug_assertions), app.path().desktop_dir()) {
                    std::thread::spawn(move || shortcut::create_once(&dir, &desktop));
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                // Cosmetic: never stop the app from starting over it.
                let _ = fit_to_display(&window);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ffmpeg_status,
            inspect_files,
            trim_file,
            cancel_job,
            preview_file,
            preview_video,
            open_preview,
            close_preview,
            install_tools,
            start_share,
            stop_share,
            update_app,
            restart_app,
            close_to_tray,
            exit_app,
            load_settings,
            save_settings
        ])
        .build(tauri::generate_context!())
        .expect("error while running ByteTrim")
        .run(|app, event| {
            // Clicking the Dock icon of a hidden app.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                window::show(app);
            }
            // Never leave a tunnel running after the app is gone.
            if let tauri::RunEvent::Exit = event {
                preview::clear();
                if let Ok(mut share) = app.state::<Sharing>().0.try_lock() {
                    *share = None;
                }
            }
        });
}
