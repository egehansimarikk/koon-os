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
    /// The surfaces that lie on each other, from the background of a panel to
    /// what is raised most, each as translucent as it is to be drawn.
    pub layers: [slint::Color; 5],
    /// Between the surfaces and what is beside them.
    pub edge: slint::Color,
    /// The Waffle family, whose surfaces are grey.
    pub waffle: bool,
    /// The lower part of a Waffle panel.
    pub footer: slint::Color,
    /// A control of that family that is neither on nor off.
    pub control: slint::Color,
}

/// The greys of the Waffle family (`waffle/looks/Looks.qml`): the bar and the
/// foot of a panel, its body, what lies on that, the same under the pointer
/// and pressed, the edge and controls.
struct Greys {
    bar: u32,
    body: u32,
    item: u32,
    hover: u32,
    pressed: u32,
    edge: u32,
    control: u32,
}

const DARK_GREYS: Greys = Greys {
    bar: 0x1c_1c1c,
    body: 0x24_2424,
    item: 0x31_3131,
    hover: 0x36_3636,
    pressed: 0x40_4040,
    edge: 0x40_4040,
    control: 0x9b_9b9b,
};

const LIGHT_GREYS: Greys = Greys {
    bar: 0xee_eeee,
    body: 0xf2_f2f2,
    item: 0xfb_fbfb,
    hover: 0xff_ffff,
    pressed: 0xe6_e6e6,
    edge: 0xd0_d0d0,
    control: 0x80_7f85,
};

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
        let palette = crate::theme_sync::palette(config, theme);
        let mode = theme.mode();
        let see_through = Transparency::of(&config.impulse, theme, mode);
        let glass = match see_through {
            _ if !blurred => solid,
            Some(t) => 1. - t.background,
            None => appearance.glass(),
        };
        let scheme = if mode == Mode::Light {
            &palette.light
        } else {
            &palette.dark
        };
        let content = see_through.filter(|_| blurred).map_or(0., |t| t.content);
        let tint = config.impulse.enabled("appearance.extraBackgroundTint");
        let waffle = config.impulse.waffle();
        let greys = if mode == Mode::Light {
            LIGHT_GREYS
        } else {
            DARK_GREYS
        };
        let grey = |rgb: u32| slint::Color::from_argb_encoded(0xff00_0000 | rgb);
        let (layers, edge) = if waffle {
            let all = [greys.body, greys.item, greys.hover, greys.pressed].map(grey);
            let [body, item, hover, pressed] = all;
            // Windows 11's own are less translucent than what the other family has.
            let bar = grey(greys.bar).with_alpha(glass.max(0.84));
            ([bar, body, item, hover, pressed], grey(greys.edge))
        } else {
            let edge = scheme.outline_variant.mix(&scheme.surface, 0.4);
            (layers(scheme, tint, glass, content), edge)
        };
        Self {
            edge,
            waffle,
            footer: layers[0],
            control: if waffle {
                grey(greys.control)
            } else {
                scheme.outline
            },
            palette,
            mode,
            layers,
            glass,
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

/// `[appearance.transparency]`: how much shows through a panel, and through
/// what lies on it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transparency {
    background: f32,
    content: f32,
}

impl Transparency {
    /// None: the opacity in `shell.toml`.
    fn of(opts: &crate::impulse::Options, theme: &ThemeFile, mode: Mode) -> Option<Self> {
        let key = |name: &str| format!("appearance.transparency.{name}");
        if !opts.enabled(&key("enable")) {
            return None;
        }
        if !opts.enabled(&key("automatic")) {
            return Some(Self {
                background: (opts.number(&key("backgroundTransparency")) as f32).clamp(0., 0.6),
                content: (opts.number(&key("contentTransparency")) as f32).clamp(0., 0.9),
            });
        }
        let vibrancy = theme.wallpaper.as_deref().and_then(vibrancy).unwrap_or(0.5);
        Some(Self {
            background: automatic(vibrancy, mode == Mode::Light),
            content: 0.9,
        })
    }
}

/// The curve that end-4's Appearance.qml fits: a dull or dark wallpaper may
/// show through more than one that is colourful.
fn automatic(vibrancy: f32, light: bool) -> f32 {
    let x = vibrancy.clamp(0., 1.);
    let y = 0.5768 * x * x - 0.759 * x + 0.2896;
    (y.clamp(0., 0.22) - if light { 0.12 } else { 0. }).max(0.)
}

/// How colourful and bright a picture is on the whole, from 0 to 1. The last
/// one is remembered: every window asks, and it takes a while to read.
fn vibrancy(path: &std::path::Path) -> Option<f32> {
    use std::sync::Mutex;
    type Last = Option<(std::path::PathBuf, std::time::SystemTime, Option<f32>)>;
    static LAST: Mutex<Last> = Mutex::new(None);
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, time, value)) = &*last
        && p == path
        && *time == changed
    {
        return *value;
    }
    let value = crate::pictures::read(path).map(|picture| {
        let [r, g, b, _] = picture.thumbnail(1, 1).to_rgba8().get_pixel(0, 0).0;
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (max, min) = (f32::from(max) / 255., f32::from(min) / 255.);
        let lightness = (max + min) / 2.;
        let spread = 1. - (2. * lightness - 1.).abs();
        let saturation = if spread > 0. {
            (max - min) / spread
        } else {
            0.
        };
        (saturation + lightness) / 2.
    });
    *last = Some((path.into(), changed, value));
    value
}

/// Each layer looks like its colour on a panel, however translucent it is:
/// what it does not cover is made up for by a stronger colour.
fn layers(scheme: &koon_theme::Scheme, tint: bool, glass: f32, content: f32) -> [slint::Color; 5] {
    let base = if tint {
        scheme.surface.mix(&scheme.primary, 0.99)
    } else {
        scheme.surface
    };
    let over = |color: slint::Color| {
        let alpha = 1. - content.clamp(0., 0.95);
        let part = |c: u8, b: u8| {
            let (c, b) = (f32::from(c), f32::from(b));
            ((c - b * (1. - alpha)) / alpha).clamp(0., 255.).round() as u8
        };
        slint::Color::from_argb_u8(
            (alpha * 255.).round() as u8,
            part(color.red(), base.red()),
            part(color.green(), base.green()),
            part(color.blue(), base.blue()),
        )
    };
    [
        base.with_alpha(glass),
        over(scheme.surface_container_low),
        over(scheme.surface_container),
        over(scheme.surface_container_high),
        over(scheme.surface_container_highest),
    ]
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
    fn transparency_is_what_the_options_say() {
        let set = |values: &[(&str, serde_json::Value)]| {
            let mut config = Config::default();
            for (key, value) in values {
                config.impulse = config.impulse.with(key, value.clone());
            }
            Look::new(&config, &ThemeFile::default(), false)
        };
        let plain = set(&[]);
        assert_eq!(plain.layers[1].alpha(), 255, "opaque unless asked for");
        let own = set(&[
            ("appearance.transparency.enable", true.into()),
            ("appearance.transparency.automatic", false.into()),
            ("appearance.transparency.backgroundTransparency", 0.2.into()),
            ("appearance.transparency.contentTransparency", 0.5.into()),
        ]);
        assert!((own.glass - 0.8).abs() < 1e-6);
        assert_eq!(own.layers[0].alpha(), 204);
        assert_eq!(own.layers[1].alpha(), 128);
        // On its background it looks as it does without.
        let base = own.layers[0].with_alpha(1.);
        let seen = own.layers[2].with_alpha(1.).mix(&base, 0.5);
        let meant = plain.palette.dark.surface_container;
        for (a, b) in [
            (seen.red(), meant.red()),
            (seen.green(), meant.green()),
            (seen.blue(), meant.blue()),
        ] {
            assert!(a.abs_diff(b) <= 2, "{seen:?} {meant:?}");
        }
        assert!((automatic(0.1, false) - 0.2195).abs() < 0.001);
        assert_eq!(automatic(0.65, true), 0.);
        assert!(automatic(0.3, false) > automatic(0.6, false));
    }

    #[test]
    fn waffle_is_grey() {
        let set = |family: &str| {
            look(
                |c| c.impulse = c.impulse.with("panelFamily", family.into()),
                false,
            )
        };
        let (ii, waffle) = (set("ii"), set("waffle"));
        assert!(!ii.waffle && waffle.waffle);
        assert_eq!(ii.palette, waffle.palette, "the accent stays");
        for color in waffle.layers {
            assert!(color.red() == color.green() && color.green() == color.blue());
        }
        assert!(waffle.layers[0].alpha() < 255 && waffle.layers[1].alpha() == 255);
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
