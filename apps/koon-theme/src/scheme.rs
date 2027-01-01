//! Material You 3 colour roles, made from one seed colour with Google's HCT
//! algorithm.

use std::fmt;
use std::str::FromStr;

use material_colors::blend::harmonize;
use material_colors::color::Rgb;
pub use material_colors::dynamic_color::Variant;
use material_colors::hct::Hct;
use material_colors::palette::TonalPalette;
use material_colors::theme::ThemeBuilder;
use serde::{Deserialize, Serialize};
use slint::Color;

/// The colour a palette is made from, written as `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Seed(u32);

impl Seed {
    /// Warm sand. Together with [`Style::Neutral`] it gives charcoal surfaces
    /// and a muted accent: the look without a wallpaper.
    pub const FALLBACK: Self = Self(0x9c_7f63);

    /// From `0xRRGGBB`.
    pub const fn new(rgb: u32) -> Self {
        Self(rgb & 0xff_ffff)
    }

    /// `0xRRGGBB`.
    pub const fn rgb(self) -> u32 {
        self.0
    }

    /// Has no hue of its own: a palette made from it would get a random one.
    pub fn is_grey(self) -> bool {
        Hct::new(Rgb::from_u32(self.0)).get_chroma() < 5.0
    }

    /// The seed of a wallpaper, chosen by Material's scoring: a colour that is
    /// both common and colourful. `None` for a picture without colours.
    #[cfg(feature = "image")]
    pub fn from_image(image: &image::DynamicImage) -> Option<Self> {
        use material_colors::quantize::{Quantizer, QuantizerCelebi};
        use material_colors::score::Score;

        /// Enough to tell the colours apart, and quick.
        const SIDE: u32 = 112;
        let small = image.thumbnail(SIDE, SIDE).into_rgba8();
        let pixels: Vec<Rgb> =
            small.pixels().filter(|p| p.0[3] > 127).map(|p| Rgb::new(p.0[0], p.0[1], p.0[2])).collect();
        if pixels.is_empty() {
            return None;
        }
        // Black cannot win the scoring, so it stands for "nothing suitable".
        let nothing = Rgb::new(0, 0, 0);
        let colors = QuantizerCelebi::quantize(&pixels, 128).color_to_count;
        let best = Score::score(&colors, Some(1), Some(nothing), None);
        best.first().filter(|c| **c != nothing).map(|c| Self::from(*c))
    }
}

impl From<Rgb> for Seed {
    fn from(c: Rgb) -> Self {
        Self(u32::from_be_bytes([0, c.red, c.green, c.blue]))
    }
}

impl From<Color> for Seed {
    fn from(c: Color) -> Self {
        Self(u32::from_be_bytes([0, c.red(), c.green(), c.blue()]))
    }
}

impl From<Seed> for Color {
    fn from(seed: Seed) -> Self {
        let [_, r, g, b] = seed.0.to_be_bytes();
        Self::from_rgb_u8(r, g, b)
    }
}

impl fmt::Display for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

impl From<Seed> for String {
    fn from(seed: Seed) -> Self {
        seed.to_string()
    }
}

/// The text is not a colour like `#9c7f63`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAColor(String);

impl fmt::Display for NotAColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\" is not a colour like #9c7f63", self.0)
    }
}

impl std::error::Error for NotAColor {}

impl FromStr for Seed {
    type Err = NotAColor;

    /// Accepts `#rrggbb` and `#rgb`, with or without the `#`.
    fn from_str(text: &str) -> Result<Self, NotAColor> {
        let hex = text.trim();
        let hex = hex.strip_prefix('#').unwrap_or(hex);
        let digits: String = match hex.len() {
            6 => hex.to_owned(),
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            _ => return Err(NotAColor(text.to_owned())),
        };
        // `from_str_radix` alone also accepts a sign.
        let valid = digits.bytes().all(|b| b.is_ascii_hexdigit());
        let rgb = valid.then(|| u32::from_str_radix(&digits, 16).ok()).flatten();
        rgb.map(Self).ok_or_else(|| NotAColor(text.to_owned()))
    }
}

impl TryFrom<String> for Seed {
    type Error = NotAColor;

    fn try_from(text: String) -> Result<Self, NotAColor> {
        text.parse()
    }
}

/// How much of the seed's colour a palette shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Material You's own: calm accents, almost neutral surfaces.
    #[default]
    Tonal,
    /// Hardly any colour.
    Neutral,
    /// Strong accents.
    Vibrant,
    /// Accents in other hues than the seed.
    Expressive,
}

impl Style {
    fn variant(self) -> Variant {
        match self {
            Self::Tonal => Variant::TonalSpot,
            Self::Neutral => Variant::Neutral,
            Self::Vibrant => Variant::Vibrant,
            Self::Expressive => Variant::Expressive,
        }
    }
}

/// Defines [`Scheme`] with its list of names, so that no role can be missing
/// where they are copied.
macro_rules! roles {
    ($($(#[$doc:meta])* $role:ident,)*) => {
        /// The colours of one theme. The names are Material's; `success` and
        /// `warning` follow the same pattern.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Scheme {
            $($(#[$doc])* pub $role: Color,)*
        }

        impl Scheme {
            /// Every role with its name.
            pub fn roles(&self) -> impl Iterator<Item = (&'static str, Color)> {
                [$((stringify!($role), self.$role)),*].into_iter()
            }

            /// Changes every colour.
            #[must_use]
            pub fn map(self, change: impl Fn(Color) -> Color) -> Self {
                Self { $($role: change(self.$role)),* }
            }
        }
    };
}
roles! {
    primary,
    on_primary,
    primary_container,
    on_primary_container,
    secondary,
    on_secondary,
    secondary_container,
    on_secondary_container,
    tertiary,
    on_tertiary,
    tertiary_container,
    on_tertiary_container,
    error,
    on_error,
    error_container,
    on_error_container,
    success,
    on_success,
    success_container,
    on_success_container,
    warning,
    on_warning,
    warning_container,
    on_warning_container,
    surface,
    surface_dim,
    surface_bright,
    surface_container_lowest,
    surface_container_low,
    surface_container,
    surface_container_high,
    surface_container_highest,
    on_surface,
    on_surface_variant,
    outline,
    outline_variant,
    inverse_surface,
    inverse_on_surface,
    inverse_primary,
}

/// Turns the hue of `color` towards `other`: by `harmony` of the way (0 to 1),
/// but `most` degrees at most. Then its tone is multiplied by `tone`.
#[must_use]
pub fn harmonized(color: Color, other: Color, harmony: f64, most: f64, tone: f64) -> Color {
    let hct = |c: Color| Hct::new(Rgb::new(c.red(), c.green(), c.blue()));
    let (from, to) = (hct(color), hct(other));
    // The shorter way round, from -180 to 180.
    let way = (to.get_hue() - from.get_hue() + 540.).rem_euclid(360.) - 180.;
    let turn = (way.abs() * harmony).min(most).copysign(way);
    let hue = (from.get_hue() + turn).rem_euclid(360.);
    let tone = (from.get_tone() * tone).clamp(0., 100.);
    self::color(Rgb::from(Hct::from(hue, from.get_chroma(), tone)))
}

/// A colour with a fixed meaning, and what is drawn on it.
struct Signal {
    main: Color,
    on_main: Color,
    container: Color,
    on_container: Color,
}

impl Signal {
    /// As calm as the rest of the palette; Material's own error red is not.
    const CHROMA: f64 = 48.0;

    /// The hue of `color`, in the tones that Material uses.
    fn new(color: Rgb, dark: bool) -> Self {
        let palette = TonalPalette::of(Hct::new(color).get_hue(), Self::CHROMA);
        let [main, on_main, container, on_container] =
            if dark { [80, 20, 30, 90] } else { [40, 100, 90, 10] }.map(|t| self::color(palette.tone(t)));
        Self { main, on_main, container, on_container }
    }
}

const RED: Rgb = Rgb::new(0xb3, 0x26, 0x1e);
const GREEN: Rgb = Rgb::new(0x3f, 0x9c, 0x6b);
const AMBER: Rgb = Rgb::new(0xc8, 0x8a, 0x1a);

fn color(c: Rgb) -> Color {
    Color::from_rgb_u8(c.red, c.green, c.blue)
}

/// The colours made from one seed, for a dark and a light theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: Scheme,
    pub light: Scheme,
}

impl Palette {
    pub fn new(seed: Seed, style: Style) -> Self {
        // Any hue is right for grey; keep the fallback's instead of the red
        // that the algorithm picks.
        let (seed, style) = if seed.is_grey() { (Seed::FALLBACK, Style::Neutral) } else { (seed, style) };
        Self::with_variant(seed, style.variant())
    }

    /// Use an explicit Material variant without changing other apps' style defaults.
    pub fn with_variant(seed: Seed, variant: Variant) -> Self {
        let source = Rgb::from_u32(seed.rgb());
        let schemes = ThemeBuilder::with_source(source).variant(variant).build().schemes;
        let convert = |s: material_colors::scheme::Scheme, dark: bool| {
            let error = Signal::new(RED, dark);
            // Moved a little towards the seed, so that they fit in. Red must
            // not turn orange.
            let success = Signal::new(harmonize(GREEN, source), dark);
            let warning = Signal::new(harmonize(AMBER, source), dark);
            Scheme {
                primary: color(s.primary),
                on_primary: color(s.on_primary),
                primary_container: color(s.primary_container),
                on_primary_container: color(s.on_primary_container),
                secondary: color(s.secondary),
                on_secondary: color(s.on_secondary),
                secondary_container: color(s.secondary_container),
                on_secondary_container: color(s.on_secondary_container),
                tertiary: color(s.tertiary),
                on_tertiary: color(s.on_tertiary),
                tertiary_container: color(s.tertiary_container),
                on_tertiary_container: color(s.on_tertiary_container),
                error: error.main,
                on_error: error.on_main,
                error_container: error.container,
                on_error_container: error.on_container,
                success: success.main,
                on_success: success.on_main,
                success_container: success.container,
                on_success_container: success.on_container,
                warning: warning.main,
                on_warning: warning.on_main,
                warning_container: warning.container,
                on_warning_container: warning.on_container,
                surface: color(s.surface),
                surface_dim: color(s.surface_dim),
                surface_bright: color(s.surface_bright),
                surface_container_lowest: color(s.surface_container_lowest),
                surface_container_low: color(s.surface_container_low),
                surface_container: color(s.surface_container),
                surface_container_high: color(s.surface_container_high),
                surface_container_highest: color(s.surface_container_highest),
                on_surface: color(s.on_surface),
                on_surface_variant: color(s.on_surface_variant),
                outline: color(s.outline),
                outline_variant: color(s.outline_variant),
                inverse_surface: color(s.inverse_surface),
                inverse_on_surface: color(s.inverse_on_surface),
                inverse_primary: color(s.inverse_primary),
            }
        };
        Self { dark: convert(schemes.dark, true), light: convert(schemes.light, false) }
    }
}

impl Default for Palette {
    /// The look without a wallpaper.
    fn default() -> Self {
        Self::new(Seed::FALLBACK, Style::Neutral)
    }
}

/// The WCAG contrast ratio of two opaque colours, from 1 to 21.
pub fn contrast(a: Color, b: Color) -> f64 {
    let luminance = |c: Color| {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(c.red()) + 0.7152 * channel(c.green()) + 0.0722 * channel(c.blue())
    };
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: [u32; 9] =
        [0x9c_7f63, 0x38_bdf8, 0xf9_7316, 0xa8_55f7, 0x22_c55e, 0xff_0000, 0x1e_1b4b, 0x80_8080, 0];
    const STYLES: [Style; 4] = [Style::Tonal, Style::Neutral, Style::Vibrant, Style::Expressive];

    fn schemes() -> impl Iterator<Item = (String, Scheme)> {
        SEEDS.into_iter().flat_map(|seed| {
            STYLES.into_iter().flat_map(move |style| {
                let palette = Palette::new(Seed::new(seed), style);
                let name = move |theme| format!("#{seed:06x} {style:?} {theme}");
                [(name("dark"), palette.dark), (name("light"), palette.light)]
            })
        })
    }

    #[test]
    fn seeds_are_written_as_hex() {
        assert_eq!("#38bdf8".parse(), Ok(Seed::new(0x38_bdf8)));
        assert_eq!(" F97316 ".parse(), Ok(Seed::new(0xf9_7316)));
        assert_eq!("#fff".parse(), Ok(Seed::new(0xff_ffff)));
        assert_eq!(Seed::new(0x00_12ab).to_string(), "#0012ab");
        for bad in ["", "#12345", "#zzzzzz", "+12345", "##38bdf8", "orange"] {
            assert!(bad.parse::<Seed>().is_err(), "{bad}");
        }
    }

    /// WCAG AA, for every seed and style: 4.5:1 for text on what it is used on.
    #[test]
    fn text_is_readable() {
        for (name, s) in schemes() {
            let surfaces = [
                s.surface,
                s.surface_dim,
                s.surface_container_lowest,
                s.surface_container_low,
                s.surface_container,
                s.surface_container_high,
                s.surface_container_highest,
            ];
            let mut pairs = vec![
                (s.on_primary, s.primary),
                (s.on_primary_container, s.primary_container),
                (s.on_secondary, s.secondary),
                (s.on_secondary_container, s.secondary_container),
                (s.on_tertiary, s.tertiary),
                (s.on_tertiary_container, s.tertiary_container),
                (s.on_error, s.error),
                (s.on_error_container, s.error_container),
                (s.on_success, s.success),
                (s.on_success_container, s.success_container),
                (s.on_warning, s.warning),
                (s.on_warning_container, s.warning_container),
                (s.inverse_on_surface, s.inverse_surface),
            ];
            for surface in surfaces {
                pairs.extend([(s.on_surface, surface), (s.on_surface_variant, surface)]);
            }
            for (text, on) in pairs {
                let ratio = contrast(text, on);
                assert!(ratio >= 4.5, "{name}: {text:?} on {on:?} is {ratio:.2}:1");
            }
            // Accents are also text and icons on cards.
            for accent in [s.primary, s.error, s.success, s.warning] {
                let ratio = contrast(accent, s.surface_container);
                assert!(ratio >= 4.5, "{name}: {accent:?} on a card is {ratio:.2}:1");
            }
        }
    }

    /// The surfaces rise in small, even steps, in both themes.
    #[test]
    fn surfaces_rise() {
        for (name, s) in schemes() {
            let steps = [
                s.surface_container_lowest,
                s.surface_container_low,
                s.surface_container,
                s.surface_container_high,
                s.surface_container_highest,
            ];
            let from_lowest = steps.map(|c| contrast(c, s.surface_container_lowest));
            assert!(from_lowest.is_sorted(), "{name}: {from_lowest:?}");
        }
    }

    /// No icy blue without a wallpaper: the fallback is warm and muted.
    #[test]
    fn the_fallback_is_warm_and_muted() {
        for scheme in [Palette::default().dark, Palette::default().light] {
            for (role, c) in scheme.roles() {
                if role.contains("success") {
                    continue;
                }
                assert!(c.red() >= c.blue(), "{role} is cold: {c:?}");
            }
        }
        let primary = Palette::default().dark.primary;
        let spread = primary.red() - primary.blue();
        assert!((20..=110).contains(&spread), "{primary:?} is not muted");
    }

    #[test]
    fn grey_seeds_get_the_neutral_fallback() {
        assert!(Seed::new(0x80_8080).is_grey());
        assert!(!Seed::FALLBACK.is_grey());
        assert_eq!(Palette::new(Seed::new(0x77_7777), Style::Vibrant), Palette::default());
    }

    #[cfg(feature = "image")]
    #[test]
    fn a_picture_gives_its_most_suitable_colour() {
        use image::{DynamicImage, Rgb as Pixel, RgbImage, Rgba, RgbaImage};
        // Mostly dark grey with an orange corner.
        let picture = RgbImage::from_fn(200, 200, |x, y| {
            if x < 70 && y < 70 { Pixel([240, 120, 20]) } else { Pixel([40, 40, 40]) }
        });
        let seed = Seed::from_image(&DynamicImage::from(picture)).unwrap();
        let [_, r, g, b] = seed.rgb().to_be_bytes();
        assert!(r > 200 && g < 160 && b < 90, "{seed}");

        let grey = RgbImage::from_pixel(50, 50, Pixel([90, 90, 90]));
        assert_eq!(Seed::from_image(&DynamicImage::from(grey)), None);
        let empty = RgbaImage::from_pixel(50, 50, Rgba([240, 120, 20, 0]));
        assert_eq!(Seed::from_image(&DynamicImage::from(empty)), None);
    }
}
