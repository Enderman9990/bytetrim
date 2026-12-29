//! Preferences kept in a plain JSON file in the app's config folder, so they
//! survive updates, reinstalls and a cleared web view.

use std::fs;
use std::path::Path;

pub fn load(file: &Path) -> String {
    fs::read_to_string(file).unwrap_or_else(|_| "{}".into())
}

/// Written beside the old file and renamed over it, so a crash never leaves
/// half a settings file behind.
pub fn save(file: &Path, json: &str) -> Result<(), String> {
    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(json)
        .map_err(|e| e.to_string())?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let temp = file.with_extension("tmp");
    fs::write(&temp, json)
        .and_then(|()| fs::rename(&temp, file))
        .map_err(|e| e.to_string())
}
