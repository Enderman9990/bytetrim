//! A desktop shortcut, written on the first launch.

use std::fs;
use std::path::{Path, PathBuf};

fn location(desktop: &Path) -> PathBuf {
    desktop.join(if cfg!(windows) {
        "ByteTrim.lnk"
    } else if cfg!(target_os = "macos") {
        "ByteTrim"
    } else {
        "ByteTrim.desktop"
    })
}

/// Whether `link` is a shortcut an earlier version wrote and should replace.
fn outdated(link: &Path) -> bool {
    if cfg!(windows) {
        false
    } else if cfg!(target_os = "macos") {
        fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink())
    } else {
        fs::read_to_string(link).is_ok_and(|text| text.lines().any(|l| l == "Name=ByteTrim"))
    }
}

/// Create the shortcut in `desktop` pointing at `program` unless one exists.
pub fn write(desktop: &Path, program: &Path, icon: Option<&Path>) -> Result<(), String> {
    let link = location(desktop);
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = icon;
    #[cfg(windows)]
    {
        if link.exists() {
            return Ok(());
        }
        // Paths travel as environment variables, never as script text.
        let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:BT_LINK);\
            $s.TargetPath=$env:BT_TARGET;$s.WorkingDirectory=Split-Path $env:BT_TARGET;$s.Save()";
        let status = {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("BT_LINK", &link)
                .env("BT_TARGET", program)
                .creation_flags(0x0800_0000)
                .status()
        };
        match status {
            Ok(s) if s.success() => Ok(()),
            _ => Err("Could not create the shortcut".into()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        if fs::symlink_metadata(&link).is_ok() {
            return Ok(());
        }
        std::os::unix::fs::symlink(program, link).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        if link.exists() {
            return Ok(());
        }
        let escaped = program
            .display()
            .to_string()
            .replace('\\', r"\\")
            .replace('"', "\\\"");
        let icon = icon.map_or(String::new(), |p| format!("Icon={}\n", p.display()));
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=ByteTrim\nExec=\"{escaped}\"\n{icon}\
             Terminal=false\nCategories=Utility;\n"
        );
        let executable = || fs::set_permissions(&link, fs::Permissions::from_mode(0o755));
        fs::write(&link, entry)
            .and_then(|()| executable())
            .map_err(|e| e.to_string())?;
        trust(&link);
        // A second change makes the desktop read the trust flag right away.
        executable().map_err(|e| e.to_string())
    }
}

/// GNOME shows "Allow Launching" until a desktop file is marked trusted.
#[cfg(all(unix, not(target_os = "macos")))]
fn trust(link: &Path) {
    // An AppImage points these at its own libraries, which breaks `gio`.
    let _ = std::process::Command::new("gio")
        .arg("set")
        .arg(link)
        .args(["metadata::trusted", "true"])
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("GIO_MODULE_DIR")
        .env_remove("GIO_EXTRA_MODULES")
        .status();
}

/// Write the shortcut on first launch, or replace one from an earlier version.
/// A shortcut the user deleted stays deleted.
pub fn refresh(data_dir: &Path, desktop: &Path, program: &Path) {
    let marker = data_dir.join("shortcut-v2");
    if marker.exists() {
        return;
    }
    let first = !data_dir.join("shortcut-created").exists();
    let link = location(desktop);
    let old = outdated(&link);
    let _ = fs::create_dir_all(data_dir);
    if first || old {
        let icon = data_dir.join("icon.png");
        let icon = fs::write(&icon, include_bytes!("../icons/128x128.png"))
            .is_ok()
            .then_some(icon);
        if old && fs::remove_file(&link).is_err() {
            return;
        }
        if write(desktop, program, icon.as_deref()).is_err() {
            return;
        }
    }
    let _ = fs::write(marker, b"");
}

pub fn create_once(data_dir: &Path, desktop: &Path) {
    let program = match crate::update::current_target() {
        Some(crate::update::Target::File(p) | crate::update::Target::Bundle(p)) => p,
        _ => return,
    };
    // macOS runs a freshly downloaded app from a temporary copy; a link to that
    // would soon point nowhere.
    if !program.to_string_lossy().contains("/AppTranslocation/") {
        refresh(data_dir, desktop, &program);
    }
}
