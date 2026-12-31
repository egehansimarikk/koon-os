//! The user's folders, and small copies of the pictures in them.

use std::path::{Path, PathBuf};

use image::imageops::FilterType;

use crate::pictures::{self, Pixels};

pub fn home() -> PathBuf {
    std::env::var_os("HOME").unwrap_or_default().into()
}

/// A folder of `user-dirs.dirs`, such as `PICTURES`. They have other names in
/// other languages. `fallback` is what it is called without that file.
pub fn user_folder(name: &str, fallback: &str) -> PathBuf {
    let file = crate::config::config_home().join("user-dirs.dirs");
    let known = std::fs::read_to_string(file).unwrap_or_default();
    parse(&known, name, &home()).unwrap_or_else(|| home().join(fallback))
}

fn parse(known: &str, name: &str, home: &Path) -> Option<PathBuf> {
    let line = known.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        let key = key.strip_prefix("XDG_")?.strip_suffix("_DIR")?;
        (key == name).then(|| value.trim().trim_matches('"'))
    })?;
    match line.strip_prefix("$HOME") {
        // One that is the home folder itself is one that was given up.
        Some("" | "/") | None if !line.starts_with('/') => None,
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(line.into()),
    }
}

/// Where the user puts wallpapers.
pub fn wallpapers() -> PathBuf {
    user_folder("PICTURES", "Pictures").join("Wallpapers")
}

fn cache() -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty());
    let cache = cache.map_or_else(|| home().join(".cache"), PathBuf::from);
    cache.join("koon-shell/thumbnails")
}

/// The larger side of a stored copy.
const STORED: u32 = 640;

/// `path` in the size asked for, with round corners. Takes long the first
/// time; a small copy is kept for the next.
pub fn thumbnail(path: &Path, (width, height): (u32, u32), radius: f32) -> Option<Pixels> {
    thumbnail_in(&cache(), path, (width, height), radius)
}

fn thumbnail_in(
    cache: &Path,
    path: &Path,
    (width, height): (u32, u32),
    radius: f32,
) -> Option<Pixels> {
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let changed = changed.duration_since(std::time::UNIX_EPOCH).ok()?;
    // FNV-1a: the name must stay the same from one version to the next.
    let key = format!("{}:{}", path.display(), changed.as_nanos());
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    });
    let stored = cache.join(format!("{hash:016x}.png"));
    let small = if stored.is_file() {
        pictures::read(&stored)
    } else {
        None
    };
    let small = small.or_else(|| {
        let picture = pictures::read(path)?;
        let small = if picture.width().max(picture.height()) > STORED {
            picture.resize(STORED, STORED, FilterType::Triangle)
        } else {
            picture
        };
        // It works without the copy, only slower.
        let store = || {
            std::fs::create_dir_all(cache)?;
            let new = stored.with_extension(format!("{}.new", std::process::id()));
            let written = small.save_with_format(&new, image::ImageFormat::Png);
            written.map_err(std::io::Error::other)?;
            std::fs::rename(&new, &stored)
        };
        if let Err(err) = store() {
            log::warn!("cannot keep a copy of {}: {err}", path.display());
        }
        Some(small)
    })?;
    Some(pictures::rounded(&small, width, height, radius))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_have_the_names_of_the_language() {
        let known = "# comment\nXDG_PICTURES_DIR=\"$HOME/Resimler\"\n\
                     XDG_VIDEOS_DIR=\"/data/video\"\nXDG_DOCUMENTS_DIR=\"$HOME/\"\n";
        let home = Path::new("/home/me");
        let folder = |name| parse(known, name, home);
        assert_eq!(folder("PICTURES"), Some("/home/me/Resimler".into()));
        assert_eq!(folder("VIDEOS"), Some("/data/video".into()));
        assert_eq!(folder("DOCUMENTS"), None);
        assert_eq!(folder("MUSIC"), None);
    }

    #[test]
    fn copies_are_kept() {
        let root = std::env::temp_dir().join(format!("koon-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let picture = root.join("a.png");
        image::RgbImage::from_pixel(1000, 500, image::Rgb([9, 8, 7]))
            .save(&picture)
            .unwrap();
        let cache = root.join("cache");
        let small = thumbnail_in(&cache, &picture, (40, 30), 4.).unwrap();
        assert_eq!((small.width(), small.height()), (40, 30));
        let kept: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(image::image_dimensions(kept[0].path()).unwrap(), (640, 320));
        assert!(thumbnail_in(&cache, &picture, (40, 30), 4.).is_some());
        assert!(thumbnail_in(&cache, &root.join("no.png"), (40, 30), 4.).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
