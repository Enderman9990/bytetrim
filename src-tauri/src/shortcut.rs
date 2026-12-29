//! A desktop shortcut, written once on the first launch.

use std::fs;
use std::path::Path;

/// Create the shortcut in `desktop` pointing at `program` unless one exists.
pub fn write(desktop: &Path, program: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let link = desktop.join("ByteTrim.lnk");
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
        let link = desktop.join("ByteTrim");
        if fs::symlink_metadata(&link).is_ok() {
            return Ok(());
        }
        std::os::unix::fs::symlink(program, link).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let link = desktop.join("ByteTrim.desktop");
        if link.exists() {
            return Ok(());
        }
        let escaped = program
            .display()
            .to_string()
            .replace('\\', r"\\")
            .replace('"', "\\\"");
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=ByteTrim\nExec=\"{escaped}\"\n\
             Terminal=false\nCategories=Utility;\n"
        );
        fs::write(&link, entry)
            .and_then(|()| fs::set_permissions(&link, fs::Permissions::from_mode(0o755)))
            .map_err(|e| e.to_string())
    }
}

/// Runs once ever: a shortcut the user deletes stays deleted.
pub fn create_once(data_dir: &Path, desktop: &Path) {
    let marker = data_dir.join("shortcut-created");
    if marker.exists() {
        return;
    }
    let program = match crate::update::current_target() {
        Some(crate::update::Target::File(p) | crate::update::Target::Bundle(p)) => p,
        _ => return,
    };
    if write(desktop, &program).is_ok() {
        let _ = fs::create_dir_all(data_dir);
        let _ = fs::write(marker, b"");
    }
}
