//! The choice of light or dark, the colours and the language.
//!
//! The first two are in `~/.config/koon/theme.toml` (`koon_theme::ThemeFile`),
//! which every open app follows.

use std::cell::Cell;
use std::rc::Rc;

use futures::Stream;
use futures::channel::mpsc::unbounded;
use koon_i18n::Lang;
use koon_theme::{Mode, Palette, ThemeFile};

/// The saved look whenever it changes.
pub fn theme_updates() -> impl Stream<Item = ThemeFile> + Send + 'static {
    let (tx, themes) = unbounded();
    koon_theme::watch::watch(move |theme| tx.unbounded_send(theme).is_ok());
    themes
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
        let theme = ThemeFile::load();
        Self { lang: Rc::new(Cell::new(lang)), mode: theme.mode(), palette: theme.palette() }
    }

    /// Fixed values, for tests.
    pub fn plain(lang: Lang) -> Self {
        Self { lang: Rc::new(Cell::new(lang)), mode: Mode::System, palette: Palette::default() }
    }

    pub fn lang(&self) -> Lang {
        self.lang.get()
    }

    /// Takes over what [`theme_updates`] reports.
    pub fn adopt(&mut self, theme: &ThemeFile) {
        self.palette = theme.palette();
        self.mode = theme.mode();
    }

    /// Goes on to the next of system, light and dark. The task saves it, for
    /// the other apps.
    pub fn next_mode(&mut self) -> impl Future<Output = Result<(), String>> + Send + use<> {
        let mode = self.mode.next();
        self.mode = mode;
        async move {
            tokio::task::spawn_blocking(move || ThemeFile::update(|theme| theme.mode = Some(mode)))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| format!("{}: {e}", koon_theme::file::FILE))
        }
    }
}
