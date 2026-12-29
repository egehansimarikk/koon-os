//! What all windows of the shell look like: the palette, how much shows
//! through them, and how fast they move.
//!
//! It comes from `[appearance]` in `shell.toml`, `theme.toml` (the wallpaper's
//! colour, light or dark) and light mode ([`crate::perf`]). A program loads it
//! before its first window and follows [`stream`]; `apply_look` of
//! [`ui_bindings!`](crate::ui_bindings) gives it to a window.

use futures::{Stream, StreamExt, stream};
use koon_theme::{Mode, Palette, ThemeFile};

use crate::config::{Config, Motion};
use crate::{dbus, perf};

/// Surfaces with nothing blurred behind them are nearly opaque.
const SOLID: f32 = 0.94;

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub palette: Palette,
    pub mode: Mode,
    /// Opacity of the surfaces that the compositor blurs: panel, dock,
    /// launcher and login card.
    pub glass: f32,
    /// Opacity of menus, popups and dialogs.
    pub solid: f32,
    /// Light mode ([`crate::perf`]): no motion that is only decoration.
    pub calm: bool,
    /// Length of animations; 1 is normal.
    pub pace: f32,
}

impl Look {
    /// The look now, before it is known whether light mode is on.
    pub fn load() -> Self {
        Self::new(&Config::load(), &ThemeFile::load(), false)
    }

    pub fn new(config: &Config, theme: &ThemeFile, light: bool) -> Self {
        let appearance = &config.appearance;
        let calm = light || appearance.performance_mode;
        let solid = if config.impulse.enabled("appearance.transparency.enable")
            && config
                .impulse
                .changed("appearance.transparency.contentTransparency")
        {
            (1. - config
                .impulse
                .number("appearance.transparency.contentTransparency") as f32)
                .clamp(0.4, 1.)
        } else {
            appearance.glass().max(SOLID)
        };
        let blurred = appearance.blur && !calm;
        Self {
            palette: crate::theme_sync::palette(config, theme),
            mode: theme.mode(),
            glass: if blurred { appearance.glass() } else { solid },
            solid,
            calm,
            pace: match appearance.motion {
                _ if calm => 0.15,
                Motion::Smooth => 1.0,
                Motion::Fast => 0.6,
                Motion::Reduced => 0.15,
            },
        }
    }
}

enum Change {
    Files,
    Light(bool),
}

/// The look, then again after every change of it.
pub fn stream() -> impl Stream<Item = Look> + Send + 'static {
    let (sender, theme) = futures::channel::mpsc::unbounded();
    koon_theme::watch::watch(move |_| sender.unbounded_send(()).is_ok());
    let files = stream::select(theme, dbus::shell::reload_stream()).map(|()| Change::Files);
    let changes = stream::select(files, perf::stream().map(Change::Light));
    changes
        .scan((false, None), |(light, last), change| {
            if let Change::Light(on) = change {
                *light = on;
            }
            let look = Look::new(&Config::load(), &ThemeFile::load(), *light);
            let new = last.as_ref() != Some(&look);
            *last = Some(look.clone());
            futures::future::ready(Some(new.then_some(look)))
        })
        .filter_map(futures::future::ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_theme::{Accent, Seed};

    fn look(change: impl FnOnce(&mut Config), light: bool) -> Look {
        let mut config = Config::default();
        change(&mut config);
        Look::new(&config, &ThemeFile::default(), light)
    }

    #[test]
    fn glass_needs_blur() {
        assert_eq!(look(|_| (), false).glass, 0.78);
        for (blur, light) in [(false, false), (true, true)] {
            let look = look(|c| c.appearance.blur = blur, light);
            assert_eq!(look.glass, SOLID, "blur {blur}, light {light}");
        }
    }

    #[test]
    fn motion_never_stops_entirely() {
        // Closing animations have to end.
        for motion in Motion::ALL {
            assert!(look(|c| c.appearance.motion = motion, true).pace > 0.0);
        }
        let fast = look(|c| c.appearance.motion = Motion::Fast, false);
        assert!(fast.pace < 1.0 && !fast.calm);
    }

    #[test]
    fn a_pinned_accent_replaces_the_wallpaper() {
        let theme = ThemeFile {
            seed: Some(Seed::new(0xf9_7316)),
            ..ThemeFile::default()
        };
        let mut config = Config::default();
        let wallpaper = Look::new(&config, &theme, false);
        config.appearance.accent = Accent::Emerald;
        let pinned = Look::new(&config, &theme, false);
        assert_ne!(wallpaper.palette, pinned.palette);
        assert_eq!(pinned.palette, look(|c| *c = config, false).palette);
    }
}
