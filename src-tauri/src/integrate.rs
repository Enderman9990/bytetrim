//! "Compress with ByteTrim" in the file manager's right-click menu, for the
//! current user only. Turning it off removes everything this added.

#[cfg(unix)]
use std::fs;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

pub const LABEL: &str = "Compress with ByteTrim";
/// The argument the menu entry starts the app with.
pub const FLAG: &str = "--compress";

/// The files a command line asks to compress, if it does.
pub fn requested(args: &[String]) -> Vec<String> {
    match args.iter().position(|a| a == FLAG) {
        Some(at) => args[at + 1..]
            .iter()
            .filter(|p| Path::new(p).exists())
            .cloned()
            .collect(),
        None => Vec::new(),
    }
}

#[cfg(windows)]
pub fn apply(enable: bool, program: &Path, _home: &Path) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let user = RegKey::predef(HKEY_CURRENT_USER);
    for ext in crate::probe::EXTENSIONS {
        let key = format!(r"Software\Classes\SystemFileAssociations\.{ext}\shell\ByteTrim");
        if !enable {
            let _ = user.delete_subkey_all(&key);
            continue;
        }
        let exe = program.display();
        let write = || -> std::io::Result<()> {
            let (entry, _) = user.create_subkey(&key)?;
            entry.set_value("", &LABEL)?;
            entry.set_value("Icon", &format!("\"{exe}\""))?;
            // Explorer starts one process per selected file; they are gathered up.
            entry.set_value("MultiSelectModel", &"Player")?;
            let (command, _) = entry.create_subkey("command")?;
            command.set_value("", &format!("\"{exe}\" {FLAG} \"%1\""))
        };
        write().map_err(|e| format!("Cannot add the right-click entry: {e}"))?;
    }
    Ok(())
}

/// Where each file manager looks, and what to put there.
#[cfg(unix)]
pub fn entries(program: &Path, home: &Path) -> Vec<(PathBuf, String)> {
    let exe = program.display().to_string();
    // Inside single quotes a shell takes everything literally except a quote.
    let shell = exe.replace('\'', r"'\''");
    if cfg!(target_os = "macos") {
        let contents = home
            .join("Library/Services")
            .join(format!("{LABEL}.workflow/Contents"));
        let binary = if exe.ends_with(".app") {
            format!("{shell}/Contents/MacOS/bytetrim")
        } else {
            shell
        };
        let script = format!("'{binary}' {FLAG} \"$@\" &gt;/dev/null 2&gt;&amp;1 &amp;")
            .replace('"', "&quot;");
        vec![
            (
                contents.join("Info.plist"),
                include_str!("../integrate/Info.plist").replace("{label}", LABEL),
            ),
            (
                contents.join("document.wflow"),
                include_str!("../integrate/document.wflow").replace("{script}", &script),
            ),
        ]
    } else {
        let quoted = exe.replace('\\', r"\\").replace('"', "\\\"");
        let script = format!("#!/bin/sh\nexec '{shell}' {FLAG} \"$@\"\n");
        let dolphin = format!(
            "[Desktop Entry]\nType=Service\nMimeType=video/*;audio/*;image/*;application/pdf;\n\
             Actions=compress\nX-KDE-ServiceTypes=KonqPopupMenu/Plugin\n\n\
             [Desktop Action compress]\nName={LABEL}\nExec=\"{quoted}\" {FLAG} %F\n"
        );
        let nemo = format!(
            "[Nemo Action]\nName={LABEL}\nExec=\"{quoted}\" {FLAG} %F\nSelection=notnone\n\
             Mimetypes=video/*;audio/*;image/*;application/pdf;\n"
        );
        vec![
            (
                home.join(".local/share/nautilus/scripts").join(LABEL),
                script,
            ),
            (
                home.join(".local/share/kio/servicemenus/bytetrim.desktop"),
                dolphin,
            ),
            (
                home.join(".local/share/nemo/actions/bytetrim.nemo_action"),
                nemo,
            ),
        ]
    }
}

#[cfg(unix)]
pub fn apply(enable: bool, program: &Path, home: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    for (path, content) in entries(program, home) {
        if !enable {
            let _ = fs::remove_file(&path);
            continue;
        }
        let dir = path.parent().ok_or("No folder for the menu entry")?;
        fs::create_dir_all(dir)
            .and_then(|()| fs::write(&path, content))
            .and_then(|()| fs::set_permissions(&path, fs::Permissions::from_mode(0o755)))
            .map_err(|e| format!("Cannot add the right-click entry: {e}"))?;
    }
    Ok(())
}
