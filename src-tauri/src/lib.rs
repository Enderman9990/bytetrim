//! ByteTrim backend: Tauri commands over the compression modules.

mod convert;
mod edit;
mod estimate;
mod extras;
mod ffmpeg;
mod hidden;
mod install;
#[cfg(windows)]
mod installed;
mod integrate;
mod job;
mod options;
mod pages;
mod pdf;
mod photo;
mod preview;
mod probe;
mod settings;
mod share;
mod shortcut;
mod strip;
mod temp;
mod update;
mod video;
mod window;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow};
use tauri_plugin_notification::NotificationExt;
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

/// The clipboard stays owned by one object: on Linux the copy lives in it.
#[derive(Default)]
struct Board(Mutex<Option<arboard::Clipboard>>);

fn with_clipboard<T>(
    board: &Board,
    action: impl FnOnce(&mut arboard::Clipboard) -> Result<T, String>,
) -> Result<T, String> {
    let mut slot = board.0.lock().unwrap();
    if slot.is_none() {
        *slot = Some(arboard::Clipboard::new().map_err(|e| format!("No clipboard: {e}"))?);
    }
    action(slot.as_mut().expect("just filled"))
}

#[tauri::command]
fn paste_files(app: AppHandle, board: State<'_, Board>) -> Result<Vec<String>, String> {
    let pictures = app.path().picture_dir().map_err(|e| e.to_string())?;
    with_clipboard(&board, |c| extras::paste(c, &pictures))
}

#[tauri::command]
fn copy_files(board: State<'_, Board>, paths: Vec<PathBuf>) -> Result<(), String> {
    with_clipboard(&board, |c| extras::copy(c, &paths))
}

#[tauri::command]
async fn thumbnails(
    path: String,
    duration: f64,
    custom_path: Option<String>,
) -> Result<Vec<String>, String> {
    let tools = ffmpeg::resolve(custom_path.as_deref())?;
    extras::thumbnails(&tools, &PathBuf::from(path), duration, 10).await
}

#[tauri::command]
async fn image_preview(path: String, options: TrimOptions) -> Result<extras::ImagePreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        extras::image_preview(&PathBuf::from(path), &options)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn convert_capabilities(
    custom_path: Option<String>,
) -> Result<convert::Capabilities, String> {
    let tools = ffmpeg::resolve(custom_path.as_deref())?;
    convert::capabilities(&tools).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Converted {
    output_path: String,
    size_label: String,
}

#[tauri::command]
async fn convert_file(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    id: String,
    path: String,
    options: convert::ConvertOptions,
    custom_path: Option<String>,
) -> Result<Converted, String> {
    let tools = ffmpeg::resolve(custom_path.as_deref())?;
    let cancel = CancellationToken::new();
    jobs.0.lock().unwrap().insert(id.clone(), cancel.clone());
    let emit = |percent: f64, stage: &str| {
        let _ = app.emit(
            "convert-progress",
            ProgressEvent {
                id: &id,
                percent,
                stage,
            },
        );
    };
    let input = PathBuf::from(&path);
    let result = convert::convert(&tools, &input, &options, &cancel, &emit).await;
    jobs.0.lock().unwrap().remove(&id);
    let output = result?;
    let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
    Ok(Converted {
        output_path: output.display().to_string(),
        size_label: probe::format_size(size),
    })
}

/// The private details a file carries.
#[tauri::command]
async fn hidden_data(
    path: PathBuf,
    custom_path: Option<String>,
) -> Result<Vec<hidden::Detail>, String> {
    let kind = probe::kind_of(&path).ok_or("Unsupported file type")?;
    let tools = ffmpeg::resolve(custom_path.as_deref());
    hidden::read(&path, kind, tools.as_ref()).await
}

#[derive(Serialize)]
struct PageFiles {
    files: Vec<Converted>,
    note: Option<String>,
}

#[tauri::command]
async fn pdf_tool(
    job: pages::PageJob,
    output_dir: Option<String>,
    strip: bool,
) -> Result<PageFiles, String> {
    let (made, note) = tauri::async_runtime::spawn_blocking(move || {
        pages::run(&job, output_dir.as_deref(), strip)
    })
    .await
    .map_err(|e| e.to_string())??;
    let files = made
        .iter()
        .map(|file| Converted {
            output_path: file.display().to_string(),
            size_label: probe::format_size(fs::metadata(file).map(|m| m.len()).unwrap_or(0)),
        })
        .collect();
    Ok(PageFiles { files, note })
}

/// Which of these files are still there, for the recent results list.
#[tauri::command]
async fn existing(paths: Vec<PathBuf>) -> Vec<bool> {
    paths.iter().map(|p| p.is_file()).collect()
}

#[tauri::command]
async fn expand_files(paths: Vec<String>) -> Result<Vec<String>, String> {
    let files = tauri::async_runtime::spawn_blocking(move || probe::expand(&paths))
        .await
        .map_err(|e| e.to_string())?;
    Ok(files.iter().map(|f| f.display().to_string()).collect())
}

#[tauri::command]
async fn edit_video(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    id: String,
    path: String,
    options: edit::EditOptions,
    custom_path: Option<String>,
) -> Result<Converted, String> {
    let tools = ffmpeg::resolve(custom_path.as_deref())?;
    let cancel = CancellationToken::new();
    jobs.0.lock().unwrap().insert(id.clone(), cancel.clone());
    let emit = |percent: f64, stage: &str| {
        let _ = app.emit(
            "edit-progress",
            ProgressEvent {
                id: &id,
                percent,
                stage,
            },
        );
    };
    let input = PathBuf::from(&path);
    let result = edit::process(&tools, &input, &options, &cancel, &emit).await;
    jobs.0.lock().unwrap().remove(&id);
    let output = result?;
    let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
    Ok(Converted {
        output_path: output.display().to_string(),
        size_label: probe::format_size(size),
    })
}

#[tauri::command]
fn estimate_sizes(
    files: Vec<estimate::Facts>,
    options: TrimOptions,
) -> Vec<Option<estimate::Estimate>> {
    // Each file keeps its own cut, sent along with its facts.
    files
        .iter()
        .map(|f| estimate::estimate(f, &options))
        .collect()
}

#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) {
    // A missing notification service is not worth an error.
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Files the right-click menu handed over that the popup has not taken yet.
#[derive(Default)]
struct QuickQueue(Mutex<Vec<String>>);

/// Set when this copy was started only to compress from the file manager.
struct StartedQuietly(bool);

#[tauri::command]
fn take_quick_files(queue: State<'_, QuickQueue>) -> Vec<String> {
    std::mem::take(&mut queue.0.lock().unwrap())
}

#[tauri::command]
fn started_quietly(quiet: State<'_, StartedQuietly>) -> bool {
    quiet.0
}

/// A setting as the UI stored it; missing means its default.
fn setting(app: &AppHandle, key: &str) -> Option<String> {
    let json = settings::load(&settings_file(app).ok()?);
    let all: serde_json::Value = serde_json::from_str(&json).ok()?;
    all[format!("bytetrim.{key}")].as_str().map(str::to_string)
}

/// Queue files for the popup, opening it unless it is already there.
fn quick_compress(app: &AppHandle, files: Vec<String>) {
    app.state::<QuickQueue>().0.lock().unwrap().extend(files);
    if app.get_webview_window("quick").is_some() {
        let _ = app.emit("quick-files", ());
        return;
    }
    // Silent mode still needs a page to do the work, just not a visible one.
    let silent = setting(app, "silent").as_deref() == Some("true");
    let url = tauri::WebviewUrl::App("index.html#quick".into());
    let built = tauri::WebviewWindowBuilder::new(app, "quick", url)
        .title("ByteTrim")
        .inner_size(440.0, 300.0)
        .resizable(false)
        .center()
        .visible(!silent)
        .build();
    if let Err(e) = built {
        eprintln!("Cannot open the popup: {e}");
    }
}

/// The popup is finished with; quit if nothing else was open.
#[tauri::command]
fn close_quick(app: AppHandle) {
    if let Some(window) = app.get_webview_window("quick") {
        let _ = window.destroy();
    }
    let in_use = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false))
        || app.tray_by_id("main").is_some()
        || !app.state::<StartedQuietly>().0;
    if !in_use {
        app.exit(0);
    }
}

#[tauri::command]
fn open_main(app: AppHandle) {
    window::show(&app);
}

/// Add or remove the right-click entry to match the setting.
#[tauri::command]
fn set_context_menu(app: AppHandle, enabled: bool) -> Result<(), String> {
    // A development build must not point the system at itself.
    if cfg!(debug_assertions) {
        return Ok(());
    }
    let program = match update::current_target() {
        Some(update::Target::File(p) | update::Target::Bundle(p)) => p,
        _ => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    integrate::apply(enabled, &program, &home)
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
        // Quietly, so that a slow or missing network never holds anything up.
        let dir = dir.clone();
        std::thread::spawn(move || {
            for tool in [install::Tool::Ffmpeg, install::Tool::Cloudflared] {
                if let Err(e) = install::refresh(tool, &dir) {
                    eprintln!("Tool refresh skipped: {e}");
                }
            }
        });
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The running share; dropping it stops both the server and the tunnel.
struct Share {
    server: share::Server,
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
    minutes: u64,
) -> Result<ShareLinks, String> {
    let mut current = sharing.0.lock().await;
    *current = None;
    let files = paths.into_iter().map(PathBuf::from).collect();
    let server = share::serve(files, lifetime(minutes)).await?;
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
        server,
        _tunnel: child,
    });
    Ok(links)
}

/// Zero means until sharing stops.
fn lifetime(minutes: u64) -> Option<std::time::Duration> {
    (minutes > 0).then(|| std::time::Duration::from_secs(minutes.min(60 * 24 * 365) * 60))
}

#[tauri::command]
async fn share_status(sharing: State<'_, Sharing>) -> Result<Option<share::Status>, String> {
    let current = sharing.0.lock().await;
    Ok(current.as_ref().map(|s| s.server.stats.status()))
}

#[tauri::command]
async fn share_lifetime(sharing: State<'_, Sharing>, minutes: u64) -> Result<(), String> {
    if let Some(share) = sharing.0.lock().await.as_ref() {
        share.server.stats.last_for(lifetime(minutes));
    }
    Ok(())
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

/// Set once the main screen has drawn itself.
static UI_READY: AtomicBool = AtomicBool::new(false);
/// One update at a time, and none after one has been installed.
static UPDATING: AtomicBool = AtomicBool::new(false);

/// Install a newer release if there is one. The UI shows progress and restarts.
#[tauri::command]
async fn update_app(app: AppHandle) -> Result<Option<Updated>, String> {
    // A development build must never overwrite itself with a release.
    if cfg!(debug_assertions) || UPDATING.swap(true, Ordering::SeqCst) {
        return Ok(None);
    }
    let result = newer_release(app).await;
    if !matches!(result, Ok(Some(_))) {
        UPDATING.store(false, Ordering::SeqCst);
    }
    result
}

/// The screen is broken or never appeared, so update and restart from here.
async fn recover(app: AppHandle) {
    if matches!(update_app(app.clone()).await, Ok(Some(_))) {
        app.request_restart();
    }
}

#[tauri::command]
fn ui_ready() {
    UI_READY.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn ui_broken(app: AppHandle) {
    recover(app).await;
}

/// Release check: the screen must appear, or the build is not published.
fn check_screen() -> ! {
    for _ in 0..600 {
        if UI_READY.load(Ordering::SeqCst) {
            // Long enough for the first settings to be written.
            std::thread::sleep(Duration::from_secs(2));
            println!("Screen check passed");
            std::process::exit(0);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("Screen check failed: the window stayed blank");
    std::process::exit(1);
}

async fn newer_release(app: AppHandle) -> Result<Option<Updated>, String> {
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(target) = update::current_target() else {
            return Ok(None);
        };
        let Some(release) = update::check(&current, &target)? else {
            return Ok(None);
        };
        let _ = app.emit("update-found", &release.version);
        let progress = |percent| {
            let _ = app.emit(
                "tool-progress",
                ToolProgress {
                    name: "update",
                    percent,
                },
            );
        };
        update::apply(&release, &target, &progress)?;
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
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            let files = integrate::requested(&args);
            if files.is_empty() {
                window::show(app);
            } else {
                quick_compress(app, files);
            }
        }))
        .plugin(tauri_plugin_drag::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Jobs::default())
        .manage(Installing::default())
        .manage(Sharing::default())
        .manage(Board::default())
        .manage(QuickQueue::default())
        .on_window_event(|window, event| {
            // The UI asks whether to exit or keep running in the tray.
            if window.label() != "main" {
                if let tauri::WindowEvent::Destroyed = event {
                    let app = window.app_handle();
                    let main_shown = app
                        .get_webview_window("main")
                        .is_some_and(|w| w.is_visible().unwrap_or(false));
                    if app.state::<StartedQuietly>().0
                        && !main_shown
                        && app.tray_by_id("main").is_none()
                    {
                        app.exit(0);
                    }
                }
                // Let the popup stop its encode before it goes.
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.emit("quick-close", ());
                }
                return;
            }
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
                #[cfg(windows)]
                if let (false, Ok(exe)) = (cfg!(debug_assertions), std::env::current_exe()) {
                    if let Some(folder) = exe.parent() {
                        let version = app.package_info().version.to_string();
                        // Cosmetic: never stop the app from starting over it.
                        let _ = installed::correct(installed::RECORD, folder, &version);
                    }
                }
                let checking = std::env::var_os("BYTETRIM_SMOKE_UI").is_some();
                if let (false, Ok(desktop)) =
                    (cfg!(debug_assertions) || checking, app.path().desktop_dir())
                {
                    std::thread::spawn(move || shortcut::create_once(&dir, &desktop));
                }
            }
            let args: Vec<String> = std::env::args().collect();
            let files = integrate::requested(&args);
            app.manage(StartedQuietly(!files.is_empty()));
            if let Some(window) = app.get_webview_window("main") {
                // Cosmetic: never stop the app from starting over it.
                let _ = fit_to_display(&window);
                if std::env::var_os("BYTETRIM_SMOKE_UI").is_some() {
                    std::thread::spawn(|| check_screen());
                } else if files.is_empty() {
                    window.show()?;
                    let handle = app.handle().clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(45));
                        if !UI_READY.load(Ordering::SeqCst) {
                            tauri::async_runtime::block_on(recover(handle));
                        }
                    });
                }
            }
            if !files.is_empty() {
                quick_compress(app.handle(), files);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ffmpeg_status,
            inspect_files,
            trim_file,
            existing,
            hidden_data,
            pdf_tool,
            cancel_job,
            preview_file,
            preview_video,
            open_preview,
            close_preview,
            install_tools,
            start_share,
            share_status,
            share_lifetime,
            stop_share,
            update_app,
            restart_app,
            paste_files,
            copy_files,
            thumbnails,
            image_preview,
            notify,
            convert_capabilities,
            convert_file,
            edit_video,
            estimate_sizes,
            expand_files,
            ui_ready,
            ui_broken,
            take_quick_files,
            started_quietly,
            close_quick,
            open_main,
            set_context_menu,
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
