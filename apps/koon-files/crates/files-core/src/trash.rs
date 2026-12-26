//! The only module that uses the `trash` crate.

use std::path::{Component, Path, PathBuf};

use crate::error::{FileManagerError, Result};

/// Where the home trash keeps its files: `$XDG_DATA_HOME/Trash/files`.
pub fn trash_files_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Trash/files"))
}

/// Whether `path` is the home trash or something in it, or in the trash of
/// another volume (`.Trash/1000`, `.Trash-1000`).
pub fn is_in_trash(path: &Path) -> bool {
    trash_files_dir().is_some_and(|t| path.starts_with(t))
        || path.components().any(|c| match c {
            Component::Normal(name) => {
                name == ".Trash" || name.as_encoded_bytes().starts_with(b".Trash-")
            }
            _ => false,
        })
}

/// Moves one item to the FreeDesktop trash of its volume.
pub fn move_to_trash(path: &Path) -> Result<()> {
    let failed = |message: String| FileManagerError::Trash { path: path.to_owned(), message };
    if let Err(e) = std::fs::symlink_metadata(path) {
        return Err(FileManagerError::io(path, e));
    }
    if is_in_trash(path) {
        return Err(FileManagerError::AlreadyInTrash { path: path.to_owned() });
    }
    // `/`, `/home` and the home folder itself: never what somebody meant.
    if dirs::home_dir().is_some_and(|home| home.starts_with(path)) {
        return Err(FileManagerError::Protected { path: path.to_owned() });
    }
    trash::delete(path).map_err(|e| match e {
        trash::Error::CouldNotAccess { .. } => {
            FileManagerError::PermissionDenied { path: path.to_owned() }
        }
        trash::Error::FileSystem { path, source } => FileManagerError::io(path, source),
        trash::Error::Unknown { description } => failed(description),
        other => failed(other.to_string()),
    })
}
