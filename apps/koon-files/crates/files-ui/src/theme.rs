//! How the window looks: the palette of all Kōon apps with what the user has
//! changed in `files.toml`.

use std::collections::BTreeMap;

use koon_theme::{Accent, Palette, Scheme, ThemeFile};
use slint::{Color, ComponentHandle};

use crate::ui::{Look, MainWindow, apply_theme};

/// Default and allowed range of `glass_opacity`, as in koon-shell.
pub const GLASS_OPACITY_DEFAULT: f32 = 0.78;
pub const GLASS_OPACITY_RANGE: (f32, f32) = (0.50, 0.95);
/// The page with the files, on top of the glass.
const PAGE_OPACITY: f32 = 0.55;

type Role = fn(&mut Scheme) -> &mut Color;

/// The keys of `[colors]` and the role of the palette each one replaces.
pub const COLORS: [(&str, Role); 11] = [
    // The window behind the sidebar, toolbar and status bar: the first with
    // `blur`, the second without.
    ("surface-base", |s| &mut s.surface_container_low),
    ("surface-opaque", |s| &mut s.surface_container_low),
    ("surface-panel", |s| &mut s.surface),
    ("surface-elevated", |s| &mut s.surface_container_high),
    ("surface-interactive", |s| &mut s.surface_container_highest),
    ("border-subtle", |s| &mut s.outline_variant),
    ("border-strong", |s| &mut s.outline),
    ("text-primary", |s| &mut s.on_surface),
    ("text-secondary", |s| &mut s.on_surface_variant),
    ("accent-danger", |s| &mut s.error),
    ("accent-warning", |s| &mut s.warning),
];

/// Keys of older versions. What they coloured is now made from other colours.
pub const FORMER_COLORS: [&str; 7] = [
    "surface-hover",
    "surface-pressed",
    "border-glass",
    "edge-light",
    "shadow",
    "text-glass",
    "text-muted",
];

/// Corner radii in logical pixels. The defaults of the small ones are half the
/// height of what they round.
#[derive(Debug, Clone, PartialEq)]
pub struct Radii {
    /// Crumbs, tooltips, the rename field.
    pub sm: f32,
    /// Tiles behind file icons.
    pub tile: f32,
    /// Files, devices and menu rows.
    pub md: f32,
    /// The page, menus, cards.
    pub lg: f32,
}

impl Default for Radii {
    fn default() -> Self {
        Self { sm: 14.0, tile: 16.0, md: 18.0, lg: 20.0 }
    }
}

/// Everything that decides how the window looks besides `theme.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeConfig {
    /// Used only with `blur`.
    pub glass_opacity: f32,
    /// The compositor blurs what is behind the window, so it may be
    /// translucent. Nothing tells a window whether that is so (in Wayfire it
    /// is a rule in the user's `wayfire.ini`), hence a setting that is off by
    /// default.
    pub blur: bool,
    pub accent: Accent,
    /// Colour of folder icons; `None` = the accent.
    pub folder: Option<Color>,
    /// Font family; empty = Inter or what the system prefers.
    pub font: String,
    /// The user's colours, by the keys of [`COLORS`]. They are for the dark
    /// look; the light one keeps its own.
    pub colors: BTreeMap<String, Color>,
    pub radii: Radii,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            glass_opacity: GLASS_OPACITY_DEFAULT,
            blur: false,
            accent: Accent::Auto,
            folder: None,
            font: String::new(),
            colors: BTreeMap::new(),
            radii: Radii::default(),
        }
    }
}

impl ThemeConfig {
    /// The shared palette with the user's accent and colours.
    pub fn palette(&self, theme: &ThemeFile) -> Palette {
        let mut palette = self.accent.palette(theme);
        let unused = if self.blur { "surface-opaque" } else { "surface-base" };
        for (key, role) in COLORS {
            if key != unused
                && let Some(color) = self.colors.get(key)
            {
                *role(&mut palette.dark) = *color;
            }
        }
        palette
    }

    /// Opacity of the window and of the page on it.
    fn opacity(&self) -> (f32, f32) {
        let page = self.colors.get("surface-panel").map(|c| f32::from(c.alpha()) / 255.0);
        if !self.blur {
            return (1.0, page.unwrap_or(1.0));
        }
        let (low, high) = GLASS_OPACITY_RANGE;
        let glass = if self.glass_opacity.is_finite() {
            self.glass_opacity.clamp(low, high)
        } else {
            GLASS_OPACITY_DEFAULT
        };
        (glass, page.unwrap_or(PAGE_OPACITY))
    }

    /// Gives the window its look. Without a call it has the fallback palette.
    pub fn apply(&self, window: &MainWindow, theme: &ThemeFile) {
        apply_theme(window, &self.palette(theme), theme.mode());
        let look = window.global::<Look>();
        let (glass, page) = self.opacity();
        look.set_glass(glass);
        look.set_page(page);
        if let Some(color) = self.folder {
            look.set_folder(color);
        }
        look.set_radius_sm(self.radii.sm);
        look.set_radius_tile(self.radii.tile);
        look.set_radius_md(self.radii.md);
        look.set_radius_lg(self.radii.lg);
    }

    /// [`apply`](Self::apply), and again whenever `theme.toml` changes.
    pub fn follow(self, window: &MainWindow) {
        self.apply(window, &ThemeFile::load());
        let window = window.as_weak();
        koon_theme::watch::watch(move |theme| {
            let palette = self.palette(&theme);
            window.upgrade_in_event_loop(move |ui| apply_theme(&ui, &palette, theme.mode())).is_ok()
        });
    }
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`; the `#` is optional.
pub fn parse_color(text: &str) -> Option<Color> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    let (rgb, alpha) = match hex.split_at_checked(6) {
        Some((rgb, alpha)) if hex.len() == 8 => (rgb, alpha),
        _ => (hex, "ff"),
    };
    if !alpha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let color = Color::from(rgb.parse::<koon_theme::Seed>().ok()?);
    let alpha = u8::from_str_radix(alpha, 16).ok()?;
    Some(Color::from_argb_u8(alpha, color.red(), color.green(), color.blue()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_theme::{Seed, contrast};

    const WHITE: Color = Color::from_rgb_u8(255, 255, 255);
    const BLACK: Color = Color::from_rgb_u8(0, 0, 0);

    /// `top` with this opacity over an opaque `bottom`.
    fn over(top: Color, opacity: f32, bottom: Color) -> Color {
        let mix =
            |t: u8, b: u8| (f32::from(b) + (f32::from(t) - f32::from(b)) * opacity).round() as u8;
        Color::from_rgb_u8(
            mix(top.red(), bottom.red()),
            mix(top.green(), bottom.green()),
            mix(top.blue(), bottom.blue()),
        )
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color("#d48950"), Some(Color::from_rgb_u8(0xd4, 0x89, 0x50)));
        assert_eq!(parse_color("fff"), Some(WHITE));
        assert_eq!(parse_color("#12345678"), Some(Color::from_argb_u8(0x78, 0x12, 0x34, 0x56)));
        for bad in ["", "#", "#12", "#ggg", "blue", "#1234567", "#ş1", "#123456+8", "#12345ş8"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn opacity_is_clamped() {
        for (set, used) in [(0.78, 0.78), (0.0, 0.5), (7.0, 0.95), (f32::NAN, 0.78)] {
            let theme = ThemeConfig { glass_opacity: set, blur: true, ..ThemeConfig::default() };
            assert_eq!(theme.opacity().0, used, "{set}");
        }
    }

    /// Contrast alone is not enough: sharp text behind the window is
    /// distracting even where ours passes. So nothing shows through unless
    /// the user says that it is blurred.
    #[test]
    fn nothing_shows_through_by_default() {
        for glass_opacity in [GLASS_OPACITY_RANGE.0, GLASS_OPACITY_DEFAULT] {
            let theme = ThemeConfig { glass_opacity, ..ThemeConfig::default() };
            assert!(!theme.blur);
            assert_eq!(theme.opacity(), (1.0, 1.0));
        }
    }

    /// The worst case for glass: a white window behind the dark look, a black
    /// one behind the light look. Blur does not make that any better.
    #[test]
    fn text_is_readable_over_any_background() {
        let config = ThemeConfig { blur: true, ..ThemeConfig::default() };
        let (glass, page) = config.opacity();
        let seeds = [None, Some(0xf9_7316), Some(0x22_c55e), Some(0x25_63eb), Some(0xd9_46ef)];
        for seed in seeds.map(|seed| seed.map(Seed::new)) {
            let palette = config.palette(&ThemeFile { seed, ..ThemeFile::default() });
            for (scheme, behind) in [(palette.dark, WHITE), (palette.light, BLACK)] {
                let glass = over(scheme.surface_container_low, glass, behind);
                let page = over(scheme.surface, page, glass);
                for (name, text, on) in [
                    ("text on the glass", scheme.on_surface, glass),
                    ("secondary text on the glass", scheme.on_surface_variant, glass),
                    ("text on the page", scheme.on_surface, page),
                    ("secondary text on the page", scheme.on_surface_variant, page),
                ] {
                    let ratio = contrast(text, on);
                    assert!(ratio >= 4.5, "{name}, seed {seed:?}: {ratio:.2}");
                }
            }
        }
    }

    #[test]
    fn own_colours_replace_roles_of_the_dark_palette() {
        let mut config = ThemeConfig::default();
        let shared = Palette::default();
        assert_eq!(config.palette(&ThemeFile::default()), shared);
        config.colors.insert("surface-base".into(), BLACK);
        config.colors.insert("text-primary".into(), WHITE);
        let palette = config.palette(&ThemeFile::default());
        assert_eq!(palette.dark.on_surface, WHITE);
        // That one is for the glass only.
        assert_eq!(palette.dark.surface_container_low, shared.dark.surface_container_low);
        assert_eq!(palette.light, shared.light);
        config.blur = true;
        assert_eq!(config.palette(&ThemeFile::default()).dark.surface_container_low, BLACK);
    }
}
