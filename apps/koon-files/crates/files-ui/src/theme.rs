//! `ThemeConfig`: the only source of colours, radii and fonts.
//!
//! The defaults are the tokens of koon-shell's `DESIGN.md`. The Slint side has
//! no values of its own; [`ThemeConfig::apply`] sets every property of its
//! `Theme` global.

use slint::{Color, ComponentHandle};

use crate::ui::{MainWindow, Theme};

/// Default and allowed range of `glass_opacity`, as in koon-shell.
pub const GLASS_OPACITY_DEFAULT: f32 = 0.78;
pub const GLASS_OPACITY_RANGE: (f32, f32) = (0.50, 0.95);
/// The accent without a wallpaper palette or a user setting.
pub const ACCENT_FALLBACK: Color = rgb(0x8ab4f8);

const WHITE: Color = rgb(0xffffff);
const BLACK: Color = rgb(0x000000);

const fn rgb(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const fn rgba(rgb: u32, alpha: u8) -> Color {
    Color::from_argb_u8(alpha, (rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Defines [`Tokens`] once: field, key in `[colors]`, default.
macro_rules! tokens {
    ($($(#[$doc:meta])* $field:ident $key:literal = $default:expr;)*) => {
        /// The colours a user can change under `[colors]`.
        #[derive(Debug, Clone, PartialEq)]
        pub struct Tokens { $($(#[$doc])* pub $field: Color,)* }

        impl Default for Tokens {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }

        impl Tokens {
            pub const KEYS: &[&str] = &[$($key),*];

            /// The token with this name, or `None` for an unknown one.
            pub fn get_mut(&mut self, key: &str) -> Option<&mut Color> {
                match key {
                    $($key => Some(&mut self.$field),)*
                    _ => None,
                }
            }
        }
    };
}

tokens! {
    /// Glass behind the sidebar, toolbar and status bar. Its alpha is
    /// `glass_opacity`.
    surface_base "surface-base" = rgb(0x121216);
    /// Replaces the glass when nothing blurs what is behind it. Solid: at
    /// 94 %, as in the shell, bold text still shows through.
    surface_opaque "surface-opaque" = rgb(0x141418);
    /// The page with the files, on top of the glass.
    surface_panel "surface-panel" = rgba(0x121216, 140);
    /// Menus and cards. Nearly opaque, because nothing blurs the text
    /// behind them.
    surface_elevated "surface-elevated" = rgba(0x1c1d24, 250);
    surface_interactive "surface-interactive" = rgba(0xffffff, 15);
    surface_hover "surface-hover" = rgba(0xffffff, 28);
    surface_pressed "surface-pressed" = rgba(0xffffff, 41);
    border_subtle "border-subtle" = rgba(0xffffff, 23);
    border_glass "border-glass" = rgba(0xffffff, 33);
    border_strong "border-strong" = rgba(0xffffff, 46);
    edge_light "edge-light" = rgba(0xffffff, 102);
    shadow "shadow" = rgba(0x000000, 92);
    text_primary "text-primary" = rgb(0xf4f5f8);
    text_secondary "text-secondary" = rgb(0xb0b6c6);
    text_glass "text-glass" = rgba(0xf4f5f8, 209);
    text_muted "text-muted" = rgb(0x747b8e);
    accent_danger "accent-danger" = rgb(0xf28b82);
    accent_warning "accent-warning" = rgb(0xfdd663);
}

/// Corner radii in logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Radii {
    /// Crumbs, tooltips, the rename field.
    pub sm: f32,
    /// Tiles behind file icons.
    pub tile: f32,
    /// Rows, buttons, inputs.
    pub md: f32,
    /// The page, menus, cards.
    pub lg: f32,
}

impl Default for Radii {
    fn default() -> Self {
        Self { sm: 6.0, tile: 8.0, md: 10.0, lg: 14.0 }
    }
}

/// Everything that decides how the window looks. koon-shell can fill one in
/// itself instead of reading the config file.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeConfig {
    /// Used only with `blur`.
    pub glass_opacity: f32,
    /// The compositor blurs what is behind the window, so it may be
    /// translucent. Nothing tells a window whether that is so (in Wayfire it
    /// is a rule in the user's `wayfire.ini`), hence a setting that is off by
    /// default. Without it, `surface-opaque` replaces the glass.
    pub blur: bool,
    /// The resolved accent colour.
    pub accent: Color,
    /// Colour of folder icons; `None` = the accent.
    pub folder: Option<Color>,
    /// Font family; empty = Inter or the first installed fallback.
    pub font: String,
    pub tokens: Tokens,
    pub radii: Radii,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            glass_opacity: GLASS_OPACITY_DEFAULT,
            blur: false,
            accent: ACCENT_FALLBACK,
            folder: None,
            font: String::new(),
            tokens: Tokens::default(),
            radii: Radii::default(),
        }
    }
}

impl ThemeConfig {
    /// Top and bottom colour of the glass: `surface-base` with a little of
    /// the accent, lit from above. Only the colour changes, not the opacity.
    fn glass(&self) -> (Color, Color) {
        if !self.blur {
            return (self.tokens.surface_opaque, self.tokens.surface_opaque);
        }
        let (low, high) = GLASS_OPACITY_RANGE;
        let alpha = if self.glass_opacity.is_finite() {
            self.glass_opacity.clamp(low, high)
        } else {
            GLASS_OPACITY_DEFAULT
        };
        let body = lerp(self.tokens.surface_base, self.accent, 0.05);
        (lerp(body, WHITE, 0.03).with_alpha(alpha), body.with_alpha(alpha))
    }

    /// Sets every token of the window's `Theme` global.
    pub fn apply(&self, window: &MainWindow) {
        let theme = window.global::<Theme>();
        let t = &self.tokens;
        let (glass_top, glass) = self.glass();
        theme.set_surface_glass_top(glass_top);
        theme.set_surface_glass(glass);
        theme.set_surface_panel(t.surface_panel);
        theme.set_surface_elevated(t.surface_elevated);
        theme.set_surface_interactive(t.surface_interactive);
        theme.set_surface_hover(t.surface_hover);
        theme.set_surface_pressed(t.surface_pressed);
        theme.set_border_subtle(t.border_subtle);
        theme.set_border_glass(t.border_glass);
        theme.set_border_strong(t.border_strong);
        theme.set_edge_light(t.edge_light);
        theme.set_shadow(t.shadow);
        theme.set_text_primary(t.text_primary);
        theme.set_text_secondary(t.text_secondary);
        theme.set_text_glass(t.text_glass);
        theme.set_text_muted(t.text_muted);
        theme.set_accent_primary(self.accent);
        theme.set_accent_soft(self.accent.with_alpha(0.18));
        theme.set_accent_on_primary(readable_on(self.accent));
        theme.set_accent_danger(t.accent_danger);
        theme.set_accent_warning(t.accent_warning);
        theme.set_icon_folder(self.folder.unwrap_or(self.accent));
        theme.set_radius_sm(self.radii.sm);
        theme.set_radius_tile(self.radii.tile);
        theme.set_radius_md(self.radii.md);
        theme.set_radius_lg(self.radii.lg);
        theme.set_font_family(pick_font(&self.font).into());
    }
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`; the `#` is optional.
pub fn parse_color(text: &str) -> Option<Color> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let doubled: String = hex.chars().flat_map(|c| [c, c]).collect();
            u32::from_str_radix(&doubled, 16).ok().map(rgb)
        }
        6 => u32::from_str_radix(hex, 16).ok().map(rgb),
        8 => u32::from_str_radix(hex, 16).ok().map(|v| rgba(v >> 8, v as u8)),
        _ => None,
    }
}

/// An accent dark enough to vanish on the dark surfaces, lightened until it
/// stands out (4.5:1).
pub fn legible_accent(accent: Color) -> Color {
    let base = Tokens::default().surface_base;
    (0..=20)
        .map(|i| lerp(accent, WHITE, i as f32 / 20.0))
        .find(|&c| contrast(c, base) >= 4.5)
        .unwrap_or(WHITE)
}

/// Black or white, whichever reads better on `background`. One of the two
/// always has at least 4.5:1.
fn readable_on(background: Color) -> Color {
    if contrast(background, BLACK) >= contrast(background, WHITE) { BLACK } else { WHITE }
}

/// Mixes the colours; the alpha of `a` is kept.
fn lerp(a: Color, b: Color, t: f32) -> Color {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::from_argb_u8(
        a.alpha(),
        mix(a.red(), b.red()),
        mix(a.green(), b.green()),
        mix(a.blue(), b.blue()),
    )
}

fn luminance(color: Color) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(color.red()) + 0.7152 * channel(color.green()) + 0.0722 * channel(color.blue())
}

/// WCAG contrast ratio of two opaque colours.
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The preferred family if it is installed, else the first installed of the
/// shell's UI fonts. The variable build of Inter has its own name.
fn pick_font(preferred: &str) -> String {
    let mut fonts = slint::fontique_012::shared_collection();
    let preferred = preferred.trim();
    let candidates = ["Inter", "Inter Variable", "Cantarell", "Noto Sans"];
    if !preferred.is_empty() && fonts.family_by_name(preferred).is_none() {
        eprintln!("koon-files: the font “{preferred}” is not installed");
    }
    std::iter::once(preferred)
        .chain(candidates)
        .filter(|name| !name.is_empty())
        .find(|name| fonts.family_by_name(name).is_some())
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `top` over an opaque `bottom`.
    fn over(top: Color, bottom: Color) -> Color {
        lerp(bottom, top, f32::from(top.alpha()) / 255.0)
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color("#8ab4f8"), Some(rgb(0x8ab4f8)));
        assert_eq!(parse_color("fff"), Some(WHITE));
        assert_eq!(parse_color("#12345678"), Some(rgba(0x123456, 0x78)));
        for bad in ["", "#", "#12", "#ggg", "blue", "#1234567", "#ş1"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn opacity_is_clamped() {
        for (set, used) in [(0.78, 0.78), (0.0, 0.5), (7.0, 0.95), (f32::NAN, 0.78)] {
            let theme = ThemeConfig { glass_opacity: set, blur: true, ..ThemeConfig::default() };
            let alpha = f32::from(theme.glass().1.alpha()) / 255.0;
            assert!((alpha - used).abs() < 0.01, "{set} -> {alpha}");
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
            for glass in [theme.glass().0, theme.glass().1] {
                assert_eq!(over(glass, WHITE), over(glass, BLACK));
            }
        }
    }

    /// The worst case for light text on dark glass: a white window behind
    /// it. Blur does not make that any darker.
    #[test]
    fn text_is_readable_over_a_white_background() {
        let theme = ThemeConfig { blur: true, ..ThemeConfig::default() };
        let solid = ThemeConfig::default();
        let t = &theme.tokens;
        for glass in [theme.glass().0, theme.glass().1, solid.glass().0] {
            let glass = over(glass, WHITE);
            let page = over(t.surface_panel, glass);
            let hovered = over(t.surface_hover, page);
            let selected = over(theme.accent.with_alpha(0.18), page);
            let card = over(t.surface_elevated, page);
            for (name, text, on) in [
                ("primary on glass", t.text_primary, glass),
                ("glass text on glass", t.text_glass, glass),
                ("glass text on a control", t.text_glass, over(t.surface_interactive, glass)),
                ("primary on a hovered control", t.text_primary, over(t.surface_hover, glass)),
                ("secondary on the page", t.text_secondary, page),
                ("primary on a hovered row", t.text_primary, hovered),
                ("primary on a selected row", t.text_primary, selected),
                ("glass text on a selected row", t.text_glass, selected),
                ("secondary on a card", t.text_secondary, card),
                ("danger on a card", t.accent_danger, card),
            ] {
                let ratio = contrast(over(text, on), on);
                assert!(ratio >= 4.5, "{name}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn accents_stay_readable() {
        for accent in [0x000000, 0x1a237e, 0x8ab4f8, 0xfbbf24, 0x808080, 0xffffff] {
            let accent = legible_accent(rgb(accent));
            assert!(contrast(accent, Tokens::default().surface_base) >= 4.5);
            assert!(contrast(readable_on(accent), accent) >= 4.5);
        }
    }
}
