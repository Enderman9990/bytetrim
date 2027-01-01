//! ByteTrim backend. Android gets pictures and PDFs; the desktop gets everything.
// Some of the shared code only has callers on the desktop.
#![cfg_attr(mobile, allow(dead_code))]

#[cfg(desktop)]
mod desktop;
#[cfg(mobile)]
mod mobile;

#[cfg(desktop)]
mod convert;
#[cfg(desktop)]
mod edit;
#[cfg(desktop)]
mod estimate;
#[cfg(desktop)]
mod extras;
mod ffmpeg;
mod hidden;
#[cfg(desktop)]
mod install;
#[cfg(windows)]
mod installed;
#[cfg(desktop)]
mod integrate;
mod job;
mod options;
mod pages;
mod pdf;
mod photo;
#[cfg(desktop)]
mod preview;
mod probe;
mod settings;
#[cfg(desktop)]
mod share;
#[cfg(desktop)]
mod shortcut;
mod strip;
mod temp;
#[cfg(desktop)]
mod update;
mod video;
#[cfg(desktop)]
mod window;

#[cfg(all(test, desktop))]
mod tests;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    desktop::run();
    #[cfg(mobile)]
    mobile::run();
}
