//! Folders for temporary files. Linux and macOS may share `/tmp` between users,
//! so each folder has an unguessable name and only its owner can open it.

use std::fs;
use std::path::{Path, PathBuf};

pub fn private_dir(parent: &Path, label: &str) -> Result<PathBuf, String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    let name: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let dir = parent.join(format!("bytetrim-{label}-{name}"));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    // Not recursive: an existing folder is an error, never reused.
    builder.create(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}
