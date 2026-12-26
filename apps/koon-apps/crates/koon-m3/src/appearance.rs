//! The choice of light or dark, the colours and the language.
//!
//! The colours come from `koon_theme`: the wallpaper's, as saved in
//! `~/.config/koon/theme.toml`. The choice between light, dark and the
//! system's setting is kept in `~/.config/koon/appearance.json`.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use futures::Stream;
use futures::channel::mpsc::unbounded;
use koon_i18n::Lang;
use koon_theme::{Palette, ThemeFile};

/// The saved colours whenever they change.
pub fn theme_updates() -> impl Stream<Item = ThemeFile> + Send + 'static {
    let (tx, themes) = unbounded();
    koon_theme::watch::watch(move |theme| tx.unbounded_send(theme).is_ok());
    themes
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

impl Mode {
    /// The value of `Theme.appearance`.
    pub fn index(self) -> i32 {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn parse(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let name = value["mode"].as_str()?;
        [Self::System, Self::Light, Self::Dark].into_iter().find(|m| m.name() == name)
    }

    pub fn load() -> Self {
        std::fs::read_to_string(appearance_file()).ok().and_then(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub async fn save(self) -> Result<(), String> {
        let json = serde_json::json!({ "mode": self.name() });
        koon_sys::write_file(&appearance_file(), &format!("{json}\n")).await
    }
}

/// `~/.config/koon/appearance.json`.
fn appearance_file() -> PathBuf {
    koon_sys::config_dir().join("koon/appearance.json")
}

/// What the windows of an app have in common. `lang` is shared with the
/// translation callback, which is asked while the window is drawn.
#[derive(Debug, Clone)]
pub struct Shared {
    pub lang: Rc<Cell<Lang>>,
    pub mode: Mode,
    pub palette: Palette,
}

impl Shared {
    pub fn load() -> Self {
        Self::load_in(Lang::detect())
    }

    /// For apps without translations: the texts of the shared controls are in
    /// their language too.
    pub fn load_in(lang: Lang) -> Self {
        Self { lang: Rc::new(Cell::new(lang)), mode: Mode::load(), palette: ThemeFile::load().palette() }
    }

    /// Fixed values, for tests.
    pub fn plain(lang: Lang) -> Self {
        Self { lang: Rc::new(Cell::new(lang)), mode: Mode::System, palette: Palette::default() }
    }

    pub fn lang(&self) -> Lang {
        self.lang.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(Mode::parse(r#"{"mode":"light"}"#), Some(Mode::Light));
        assert_eq!(Mode::parse(r#"{"mode":"blue"}"#), None);
        assert_eq!(Mode::System.next().next().next(), Mode::System);
    }
}
