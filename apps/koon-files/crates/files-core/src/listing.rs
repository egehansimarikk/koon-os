use std::fs;
use std::path::{Path, PathBuf};

use crate::entry::Entry;
use crate::error::{At, FileManagerError, Result};

/// The unsorted contents of a directory ([`crate::arrange`] puts them in
/// order).
#[derive(Debug, Clone)]
pub struct Listing {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
}

/// Reads a directory. Blocks, so call it from a worker thread.
///
/// Fails when the directory itself cannot be read. Items that disappear while
/// it is being read are left out.
pub fn list_directory(path: &Path) -> Result<Listing> {
    if !fs::metadata(path).at(path)?.is_dir() {
        return Err(FileManagerError::NotADirectory { path: path.to_owned() });
    }
    let entries = fs::read_dir(path)
        .at(path)?
        .filter_map(|item| Entry::read(&item.ok()?.path()).ok())
        .collect();
    Ok(Listing { path: path.to_owned(), entries })
}
