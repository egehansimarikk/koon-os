use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

/// What to do when the destination already has an item of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictStrategy {
    /// Leave the existing item alone, folders with everything in them. When
    /// moving, the source stays where it is.
    Skip,
    /// Replace files and merge folders. A folder never replaces a file or the
    /// other way round.
    Overwrite,
    /// Keep both: the new one becomes `file (1).ext`.
    #[default]
    AutoRename,
}

/// Longest file name on Linux file systems, in bytes.
const NAME_MAX: usize = 255;

/// Whether something is there, even a broken symlink.
pub(crate) fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// The names that already exist in `dest_dir`, out of those of `sources`.
/// Items that are in `dest_dir` themselves don't count.
pub fn conflicts(sources: &[PathBuf], dest_dir: &Path) -> Vec<PathBuf> {
    sources
        .iter()
        .filter(|source| source.parent() != Some(dest_dir))
        .filter_map(|source| Some(dest_dir.join(source.file_name()?)))
        .filter(|target| exists(target))
        .collect()
}

/// `path` if it is free, else the first free of `name (1).ext`, `name (2).ext`…
pub fn unique_path(path: &Path) -> PathBuf {
    if !exists(path) {
        return path.to_owned();
    }
    let name = path.file_name().unwrap_or_default();
    let (stem, extension) =
        if path.is_dir() { (name, OsStr::new("")) } else { split_extension(name) };
    (1u64..)
        .map(|n| path.with_file_name(numbered(stem, n, extension)))
        .find(|candidate| !exists(candidate))
        .unwrap_or_else(|| path.to_owned())
}

fn numbered(stem: &OsStr, n: u64, extension: &OsStr) -> OsString {
    let suffix = format!(" ({n})");
    let room = NAME_MAX.saturating_sub(suffix.len() + extension.len());
    let mut name = match stem.to_str() {
        Some(text) if text.len() > room => {
            let end = (0..=room).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
            OsString::from(&text[..end])
        }
        _ => stem.to_owned(),
    };
    name.push(suffix);
    name.push(extension);
    name
}

/// Splits `archive.tar.gz` into `archive` and `.tar.gz`, `.bashrc` into
/// `.bashrc` and nothing.
fn split_extension(name: &OsStr) -> (&OsStr, &OsStr) {
    let path = Path::new(name);
    let (Some(stem), Some(text)) = (path.file_stem(), name.to_str()) else {
        return (name, OsStr::new(""));
    };
    let mut stem_len = stem.len();
    if let Some(inner) = text[..stem_len].strip_suffix(".tar")
        && !inner.is_empty()
    {
        stem_len = inner.len();
    }
    (OsStr::new(&text[..stem_len]), OsStr::new(&text[stem_len..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        let split = |s: &'static str| {
            let (a, b) = split_extension(OsStr::new(s));
            (a.to_str().unwrap(), b.to_str().unwrap())
        };
        assert_eq!(split("photo.jpg"), ("photo", ".jpg"));
        assert_eq!(split("archive.tar.gz"), ("archive", ".tar.gz"));
        assert_eq!(split(".bashrc"), (".bashrc", ""));
        assert_eq!(split("README"), ("README", ""));
        assert_eq!(split(".tar.gz"), (".tar", ".gz"));
    }

    #[test]
    fn numbers_go_up_until_a_name_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        assert_eq!(unique_path(&file), file);
        fs::write(&file, "").unwrap();
        assert_eq!(unique_path(&file), dir.path().join("a (1).txt"));
        fs::write(dir.path().join("a (1).txt"), "").unwrap();
        assert_eq!(unique_path(&file), dir.path().join("a (2).txt"));
        // The dot in a folder's name is not an extension.
        let folder = dir.path().join("v1.2");
        fs::create_dir(&folder).unwrap();
        assert_eq!(unique_path(&folder), dir.path().join("v1.2 (1)"));
    }

    #[test]
    fn long_names_are_shortened_to_fit() {
        let name = numbered(OsStr::new(&"ş".repeat(127)), 12, OsStr::new(".txt"));
        assert!(name.len() <= NAME_MAX);
        assert!(name.to_str().unwrap().ends_with(" (12).txt"));
    }
}
