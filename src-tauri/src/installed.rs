//! The version Windows lists for an installed copy. Self-update replaces only
//! the program, so the installer's record has to be brought up to date here.

use std::path::Path;

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

/// Written by the installer; winget and "Installed apps" read it.
pub const RECORD: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ByteTrim";

/// Set the record's version, but only if it describes the copy in `folder`: a
/// portable copy must not claim someone else's installation.
pub fn correct(record: &str, folder: &Path, version: &str) -> std::io::Result<bool> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = user.open_subkey_with_flags(record, KEY_READ | KEY_SET_VALUE) else {
        return Ok(false);
    };
    let location: String = key.get_value("InstallLocation")?;
    let same = |p: &str| p.trim_matches('"').trim_end_matches('\\').to_lowercase();
    if same(&location) != same(&folder.to_string_lossy()) {
        return Ok(false);
    }
    if key.get_value::<String, _>("DisplayVersion")? == version {
        return Ok(false);
    }
    key.set_value("DisplayVersion", &version)?;
    Ok(true)
}
