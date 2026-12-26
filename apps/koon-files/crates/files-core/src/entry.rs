use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::{At, Result};

/// What an item is, as far as its icon and type label are concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Folder,
    Image,
    Video,
    Audio,
    Document,
    Text,
    Code,
    Archive,
    Font,
    Application,
    BrokenLink,
    Other,
}

/// One item of a directory.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Lossy when the name is not UTF-8. Operations use [`Entry::path`].
    pub name: String,
    pub path: PathBuf,
    /// Follows symlinks: a link to a folder opens like a folder.
    pub is_dir: bool,
    pub is_symlink: bool,
    /// Size of the file (of the target for a link); 0 for folders.
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// The name starts with a dot.
    pub hidden: bool,
    pub mime: String,
    pub category: Category,
    /// The name folded for sorting and filtering ([`fold`]).
    pub(crate) key: String,
}

impl Entry {
    /// Reads one item. A broken symlink is an entry too
    /// ([`Category::BrokenLink`]), not an error.
    pub fn read(path: &Path) -> Result<Self> {
        let own = fs::symlink_metadata(path).at(path)?;
        let is_symlink = own.is_symlink();
        let target = if is_symlink { fs::metadata(path).ok() } else { Some(own.clone()) };
        let broken = target.is_none();
        let meta = target.unwrap_or(own);

        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let is_dir = meta.is_dir();
        let (mime, category) = if is_dir {
            ("inode/directory".to_owned(), Category::Folder)
        } else if broken {
            ("inode/symlink".to_owned(), Category::BrokenLink)
        } else {
            classify(path)
        };
        Ok(Self {
            hidden: name.starts_with('.'),
            key: fold(&name),
            name,
            path: path.to_owned(),
            is_dir,
            is_symlink,
            size: if meta.is_file() { meta.len() } else { 0 },
            modified: meta.modified().ok(),
            mime,
            category,
        })
    }

    /// The type column: “Folder”, “PNG image”, “Link to folder”.
    pub fn type_label(&self) -> String {
        let extension = Path::new(&self.name)
            .extension()
            .and_then(OsStr::to_str)
            .filter(|e| e.len() <= 6)
            .map(str::to_uppercase);
        let noun = match self.category {
            Category::Folder if self.is_symlink => return "Link to folder".into(),
            Category::Folder => return "Folder".into(),
            Category::BrokenLink => return "Broken link".into(),
            Category::Image => "image",
            Category::Video => "video",
            Category::Audio => "audio",
            Category::Document => "document",
            Category::Text => "text",
            Category::Code => "source",
            Category::Archive => "archive",
            Category::Font => "font",
            Category::Application => "application",
            Category::Other => "file",
        };
        match extension {
            Some(extension) => format!("{extension} {noun}"),
            None => {
                let mut chars = noun.chars();
                chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
            }
        }
    }
}

const CODE: &[&str] = &[
    "bash", "c", "cc", "cpp", "cs", "css", "fish", "go", "h", "hpp", "html", "java", "js", "json",
    "jsx", "kt", "lua", "nix", "php", "pl", "py", "rb", "rs", "sh", "slint", "sql", "swift",
    "toml", "ts", "tsx", "vue", "xml", "yaml", "yml", "zig", "zsh",
];
const TEXT: &[&str] = &["cfg", "conf", "csv", "ini", "log", "markdown", "md", "rst", "tsv", "txt"];
const DOCUMENT: &[&str] = &[
    "djvu", "doc", "docx", "epub", "mobi", "odp", "ods", "odt", "pdf", "ppt", "pptx", "rtf", "xls",
    "xlsx",
];
const ARCHIVE: &[&str] = &[
    "7z", "bz2", "cab", "gz", "iso", "lz4", "rar", "tar", "tbz", "tgz", "txz", "xz", "zip", "zst",
];
const APPLICATION: &[&str] = &[
    "appimage",
    "apk",
    "bin",
    "deb",
    "desktop",
    "exe",
    "flatpak",
    "flatpakref",
    "msi",
    "rpm",
    "run",
];

/// MIME type and category from the file name; the file is not opened.
fn classify(path: &Path) -> (String, Category) {
    let extension =
        path.extension().and_then(OsStr::to_str).map(str::to_ascii_lowercase).unwrap_or_default();
    let ext = extension.as_str();
    // `.ts` is MPEG transport stream to the MIME database, but on a desktop it
    // is TypeScript far more often, so the lists win over the guess.
    let listed = [
        (CODE, Category::Code),
        (TEXT, Category::Text),
        (DOCUMENT, Category::Document),
        (ARCHIVE, Category::Archive),
        (APPLICATION, Category::Application),
    ]
    .into_iter()
    .find_map(|(list, category)| list.contains(&ext).then_some(category));

    let mime = if ext == "ts" {
        "text/typescript".to_owned()
    } else {
        mime_guess::from_path(path).first_raw().unwrap_or("application/octet-stream").to_owned()
    };
    let category = listed.unwrap_or_else(|| match mime.split('/').next() {
        Some("image") => Category::Image,
        Some("video") => Category::Video,
        Some("audio") => Category::Audio,
        Some("font") => Category::Font,
        Some("text") => Category::Text,
        _ => Category::Other,
    });
    (mime, category)
}

/// Lower case for matching. The Turkish dotted and dotless i are folded
/// together, so “istanbul” finds “İstanbul”.
pub(crate) fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|&c| c != '\u{307}')
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_and_labels() {
        for (name, category) in [
            ("a.PNG", Category::Image),
            ("a.mkv", Category::Video),
            ("a.flac", Category::Audio),
            ("a.pdf", Category::Document),
            ("a.md", Category::Text),
            ("main.rs", Category::Code),
            ("app.ts", Category::Code),
            ("a.tar.gz", Category::Archive),
            ("a.woff2", Category::Font),
            ("setup.AppImage", Category::Application),
            ("Makefile", Category::Other),
        ] {
            assert_eq!(classify(Path::new(name)).1, category, "{name}");
        }
    }

    #[test]
    fn folding_ignores_case_and_turkish_dots() {
        assert_eq!(fold("İSTANBUL"), "istanbul");
        assert_eq!(fold("Işık"), fold("ışık"));
    }
}
