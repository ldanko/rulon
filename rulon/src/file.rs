//! Files that survive a power cut

use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

/// Replaces the contents of a file.
///
/// A failure or a power cut leaves either the previous or the new file. The new
/// file is on the disk when this function returns.
///
/// # Errors
///
/// Returns an error if the file cannot be written or replaced.
pub fn replace(path: &Path, contents: &str) -> Result<(), io::Error> {
    let temporary = path.with_added_extension("tmp");
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let mut file = File::create(&temporary)?;
    file.write_all(contents.as_bytes())?;
    // The data must be on the disk before the new name.
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    // The new name is a change of the directory.
    File::open(directory)?.sync_all()
}
