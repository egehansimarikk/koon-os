//! `~/.config/koon/theme.toml`, where all apps read their colours from.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::scheme::{Palette, Seed, Style};

const HEADER: &str = "\
# The colours of the Kōon apps. koon-wall writes this file when it sets a
# wallpaper; open apps follow a change at once.
#
# seed   the colour that all others are made from; without one, warm charcoal
# style  tonal (used if left out), neutral, vibrant or expressive

";

/// What the palette is made from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeFile {
    /// `None` is the look without a wallpaper ([`Palette::default`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<Seed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    /// The picture that the seed was taken from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<PathBuf>,
}

/// The older file that `koon-wall` wrote, still read where there is no
/// `theme.toml`.
#[derive(Deserialize)]
struct Legacy {
    accent_hex: String,
    #[serde(default)]
    wallpaper: String,
}

/// The accents that older versions used without a wallpaper: not a choice of
/// the user.
const FORMER_DEFAULTS: [Seed; 2] = [Seed::new(0x38_bdf8), Seed::new(0x8a_b4f8)];

/// `~/.config/koon`, or below `$XDG_CONFIG_HOME`.
pub fn folder() -> PathBuf {
    let absolute = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_CONFIG_HOME")
        .unwrap_or_else(|| absolute("HOME").unwrap_or_default().join(".config"))
        .join("koon")
}

pub const FILE: &str = "theme.toml";
pub const LEGACY_FILE: &str = "theme.json";

impl ThemeFile {
    pub fn palette(&self) -> Palette {
        match self.seed {
            Some(seed) => Palette::new(seed, self.style.unwrap_or_default()),
            None => Palette::new(Seed::FALLBACK, self.style.unwrap_or(Style::Neutral)),
        }
    }

    /// The saved theme, or the fallback. Mistakes in the file are reported on
    /// standard error.
    pub fn load() -> Self {
        Self::load_from(&folder())
    }

    pub fn load_from(folder: &Path) -> Self {
        let path = folder.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                eprintln!("{} is ignored: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::legacy(&folder.join(LEGACY_FILE)).unwrap_or_default(),
        }
    }

    fn legacy(path: &Path) -> Option<Self> {
        let file: Legacy = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        let seed: Seed = file.accent_hex.parse().ok()?;
        Some(Self {
            seed: Some(seed).filter(|s| !FORMER_DEFAULTS.contains(s)),
            style: None,
            wallpaper: Some(file.wallpaper).filter(|w| !w.is_empty()).map(PathBuf::from),
        })
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&folder())
    }

    /// Replaces the file in one step, so that no app reads half of it.
    pub fn save_to(&self, folder: &Path) -> io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let text = toml::to_string(self).map_err(io::Error::other)?;
        let new = folder.join(format!(".{FILE}.{}", std::process::id()));
        let written = std::fs::File::create(&new)
            .and_then(|mut file| file.write_all(format!("{HEADER}{text}").as_bytes()))
            .and_then(|()| std::fs::rename(&new, folder.join(FILE)));
        if written.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_read_as_it_was_written() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("not yet there");
        assert_eq!(ThemeFile::load_from(&folder), ThemeFile::default());
        let theme = ThemeFile {
            seed: Some(Seed::new(0xf9_7316)),
            style: Some(Style::Vibrant),
            wallpaper: Some("/home/me/ağaç \"1\".png".into()),
        };
        theme.save_to(&folder).unwrap();
        assert_eq!(ThemeFile::load_from(&folder), theme);
        ThemeFile::default().save_to(&folder).unwrap();
        assert_eq!(ThemeFile::load_from(&folder), ThemeFile::default());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing is left behind");
    }

    #[test]
    fn accepts_a_seed_alone_and_ignores_nonsense() {
        let folder = tempfile::tempdir().unwrap();
        let load = |text: &str| {
            std::fs::write(folder.path().join(FILE), text).unwrap();
            ThemeFile::load_from(folder.path())
        };
        let green = load("seed = \"#0a0\"");
        assert_eq!(green.palette(), Palette::new(Seed::new(0x00_aa00), Style::Tonal));
        assert_eq!(load("").palette(), Palette::default());
        assert_eq!(load("mode = \"later\"\nstyle = \"vibrant\"").style, Some(Style::Vibrant));
        for bad in ["seed = \"blue\"", "seed = 3", "style = \"loud\"", "seed"] {
            assert_eq!(load(bad), ThemeFile::default(), "{bad}");
        }
    }

    #[test]
    fn falls_back_to_the_older_file() {
        let folder = tempfile::tempdir().unwrap();
        let legacy = |accent: &str| {
            let json = format!(r#"{{"accent_hex":"{accent}","surface_hex":"","wallpaper":"/w.png"}}"#);
            std::fs::write(folder.path().join(LEGACY_FILE), json).unwrap();
            ThemeFile::load_from(folder.path())
        };
        let orange = legacy("#f97316");
        assert_eq!(orange.seed, Some(Seed::new(0xf9_7316)));
        assert_eq!(orange.wallpaper.as_deref(), Some(Path::new("/w.png")));
        // Sky blue was the old default, not the colour of a wallpaper.
        assert_eq!(legacy("#38bdf8").palette(), Palette::default());
        assert_eq!(legacy("orange"), ThemeFile::default());
        ThemeFile::default().save_to(folder.path()).unwrap();
        assert_eq!(legacy("#f97316").seed, None, "theme.toml wins");
    }
}
