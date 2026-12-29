//! Applying, saving and announcing the colours of a wallpaper.
//!
//! The Kōon apps read `~/.config/koon/theme.toml` ([`ThemeFile`]). Programs
//! from other repositories get the same colours from `theme.json` beside it and
//! from the D-Bus signal `org.koon.Wall.ThemeUpdated`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use koon_ipc::{ThemePalette, WallHandle};
use koon_theme::{Seed, ThemeFile, file};

use crate::gallery;
use crate::setter::{self, Backend};

/// The colours as other programs know them: those of the dark theme.
pub fn shared_palette(theme: &ThemeFile) -> ThemePalette {
    let colors = theme.palette().dark;
    let hex = |color| Seed::from(color).to_string();
    ThemePalette {
        accent_hex: hex(colors.primary),
        surface_hex: hex(colors.surface_container),
        bg_hex: hex(colors.surface),
        wallpaper: theme.wallpaper.as_ref().map(|w| w.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

pub fn to_json(palette: &ThemePalette) -> String {
    serde_json::to_string_pretty(palette).unwrap_or_default() + "\n"
}

/// Writes both files. `theme.toml` comes first: while it is missing, the apps
/// take `theme.json` for the older format.
pub async fn save_to(folder: &Path, theme: &ThemeFile) -> Result<(), String> {
    let (target, copy) = (folder.to_owned(), theme.clone());
    tokio::task::spawn_blocking(move || {
        for name in [file::FILE, file::LEGACY_FILE] {
            let path = target.join(name);
            if let Ok(meta) = path.symlink_metadata() {
                if !meta.is_file() {
                    return Err(std::io::Error::other(format!("Not a file: {}", path.display())));
                }
                let backup = target.join(format!(".{name}.koon-original"));
                if !backup.try_exists()? {
                    std::fs::hard_link(&path, backup)?;
                }
            }
        }
        copy.save_to(&target)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{}: {e}", folder.join(file::FILE).display()))?;
    koon_sys::write_file(&folder.join(file::LEGACY_FILE), &to_json(&shared_palette(theme))).await
}

pub async fn save(theme: &ThemeFile) -> Result<(), String> {
    save_to(&file::folder(), theme).await
}

/// Forgets the colour of the wallpaper, but not which picture and style.
pub fn without_seed(theme: &ThemeFile) -> ThemeFile {
    ThemeFile { seed: None, ..theme.clone() }
}

/// The seed of a picture; `None` if it has no colours. Decodes the picture off
/// the async runtime.
pub async fn seed_of(path: PathBuf) -> Result<Option<Seed>, String> {
    tokio::task::spawn_blocking(move || gallery::decode(&path).map(|image| Seed::from_image(&image)))
        .await
        .map_err(|e| e.to_string())?
}

// Hasler–Süsstrunk colourfulness, evaluated on a bounded thumbnail.
fn image_style(image: &image::DynamicImage) -> koon_theme::Style {
    let image = image.thumbnail(128, 128).to_rgb8();
    let n = (image.width() * image.height()).max(1) as f64;
    let (mut rg, mut yb, mut squares) = (0., 0., 0.);
    for pixel in image.pixels() {
        let [r, g, b] = pixel.0.map(f64::from);
        let x = (r - g).abs();
        let y = ((r + g) * 0.5 - b).abs();
        rg += x;
        yb += y;
        squares += x * x + y * y;
    }
    let mean = rg.hypot(yb) / n;
    let score = (squares / n - mean * mean).max(0.).sqrt() + 0.3 * mean;
    if score < 40. { koon_theme::Style::Neutral } else { koon_theme::Style::Tonal }
}

/// Outcome of [`apply_wallpaper`].
#[derive(Debug, Clone)]
pub struct Applied {
    pub theme: ThemeFile,
    /// Setting the wallpaper itself failed or no backend exists; the colours
    /// were still saved.
    pub warning: Option<String>,
}

/// Sets the wallpaper, and takes and saves its colours. `current` keeps the
/// user's choice of style.
pub async fn apply_wallpaper(
    path: &Path,
    backend: Option<Backend>,
    current: ThemeFile,
) -> Result<Applied, String> {
    if !path.is_file() {
        return Err(format!("{} does not exist", path.display()));
    }
    let picture = path.to_path_buf();
    let (seed, style) = tokio::task::spawn_blocking(move || {
        let image = gallery::decode(&picture)?;
        let style = if std::env::var("XDG_CURRENT_DESKTOP").as_deref() == Ok("Koon")
            && current
                .style
                .is_none_or(|s| matches!(s, koon_theme::Style::Neutral | koon_theme::Style::Tonal))
        {
            Some(image_style(&image))
        } else {
            current.style
        };
        Ok::<_, String>((Seed::from_image(&image), style))
    })
    .await
    .map_err(|e| e.to_string())??;
    let warning = match backend {
        Some(b) => setter::apply(b, path).await.err().map(|e| format!("{}: {e}", b.name())),
        None => Some(setter::MISSING.to_owned()),
    };
    let theme = ThemeFile { seed, style, wallpaper: Some(path.to_path_buf()), ..current };
    save(&theme).await?;
    Ok(Applied { theme, warning })
}

/// The colours of a new account: those of the picture that the session draws
/// (`$KOON_WALLPAPER`). `None` once anything is saved, so nobody's choice is
/// changed. The picture itself stays the session's to choose.
pub async fn first_theme(folder: &Path, session_wallpaper: Option<PathBuf>) -> Option<ThemeFile> {
    if folder.join(file::FILE).exists() || folder.join(file::LEGACY_FILE).exists() {
        return None;
    }
    let seed = seed_of(session_wallpaper.filter(|p| p.is_file())?).await.ok()??;
    Some(ThemeFile { seed: Some(seed), ..ThemeFile::default() })
}

/// Announces `theme` from a short-lived `org.koon.Wall` export (CLI modes).
/// When the window owns the name, it follows `theme.toml` and does so itself.
pub async fn broadcast(theme: &ThemeFile) {
    let palette = shared_palette(theme);
    let handle = WallHandle::serve(palette.clone()).await;
    if handle.is_active() {
        handle.publish_palette(palette).await;
        // Let the signal leave the socket before the connection drops.
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_theme::{Mode, Style};

    fn picture(folder: &Path, name: &str, color: [u8; 3]) -> PathBuf {
        let path = folder.join(name);
        image::RgbImage::from_pixel(16, 16, image::Rgb(color)).save(&path).unwrap();
        path
    }

    #[test]
    fn other_programs_get_the_same_colours() {
        let theme = ThemeFile {
            seed: Some(Seed::new(0xf9_7316)),
            wallpaper: Some("/w/ember.png".into()),
            ..ThemeFile::default()
        };
        let shared = shared_palette(&theme);
        let colors = theme.palette().dark;
        assert_eq!(shared.accent_hex.parse(), Ok(Seed::from(colors.primary)));
        assert_eq!(shared.bg_hex.parse(), Ok(Seed::from(colors.surface)));
        assert_eq!(shared.wallpaper, "/w/ember.png");
        assert_eq!(koon_ipc::palette::parse_palette(&to_json(&shared)), Some(shared));
        // koon-ipc has no colour science, so it carries the fallback as text.
        assert_eq!(shared_palette(&ThemeFile::default()), ThemePalette::default());
    }

    #[test]
    fn a_reset_only_forgets_the_colour() {
        let theme = ThemeFile {
            seed: Some(Seed::new(0xf9_7316)),
            style: Some(Style::Vibrant),
            wallpaper: Some("/w/ember.png".into()),
            mode: Some(Mode::Light),
        };
        assert_eq!(without_seed(&theme), ThemeFile { seed: None, ..theme.clone() });
    }

    #[tokio::test]
    async fn a_saved_theme_is_there_for_the_apps_and_for_other_programs() {
        let folder = tempfile::tempdir().unwrap();
        let theme = ThemeFile { seed: Some(Seed::new(0x22_aa55)), ..ThemeFile::default() };
        save_to(folder.path(), &theme).await.unwrap();
        assert_eq!(ThemeFile::load_from(folder.path()), theme);
        let json = std::fs::read_to_string(folder.path().join(file::LEGACY_FILE)).unwrap();
        assert_eq!(koon_ipc::palette::parse_palette(&json), Some(shared_palette(&theme)));
    }

    #[tokio::test]
    async fn pictures_give_their_colour() {
        let folder = tempfile::tempdir().unwrap();
        let red = seed_of(picture(folder.path(), "red.png", [220, 30, 30])).await.unwrap();
        assert!(red.is_some_and(|s| !s.is_grey()));
        assert_eq!(seed_of(picture(folder.path(), "grey.png", [90, 90, 90])).await, Ok(None));
        let missing = folder.path().join("missing.png");
        assert!(seed_of(missing.clone()).await.is_err());
        assert!(apply_wallpaper(&missing, None, ThemeFile::default()).await.is_err());
    }

    #[tokio::test]
    async fn a_new_account_starts_with_the_colours_of_its_wallpaper() {
        let folder = tempfile::tempdir().unwrap();
        let teal = picture(folder.path(), "teal.png", [20, 140, 130]);
        let first = first_theme(folder.path(), Some(teal.clone())).await.unwrap();
        assert_eq!(first.seed, seed_of(teal.clone()).await.unwrap());
        assert_eq!(first.wallpaper, None, "the session draws the picture");
        assert_eq!(first_theme(folder.path(), None).await, None);
        assert_eq!(first_theme(folder.path(), Some("/missing.png".into())).await, None);
        // Not even a reset is undone.
        ThemeFile::default().save_to(folder.path()).unwrap();
        assert_eq!(first_theme(folder.path(), Some(teal)).await, None);
    }
}
