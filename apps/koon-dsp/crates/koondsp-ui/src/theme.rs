// SPDX-License-Identifier: GPL-3.0-or-later
//! The themes to choose from. Each is a variant of the palette that all Kōon apps share.

use koon_theme::{Accent, Mode, Palette, Seed, ThemeFile};
use serde::{Deserialize, Serialize};
use slint::Color;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    /// Light or dark as in the other Kōon apps.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "dark")]
    MaterialDark,
    #[serde(rename = "light")]
    MaterialLight,
    #[serde(rename = "midnight")]
    KoonMidnight,
    #[serde(rename = "amoled")]
    Amoled,
    #[serde(rename = "amber")]
    StudioAmber,
}

impl Preset {
    /// In the order of the tiles on the settings page.
    pub const ALL: [Self; 6] = [
        Self::System,
        Self::MaterialDark,
        Self::MaterialLight,
        Self::KoonMidnight,
        Self::Amoled,
        Self::StudioAmber,
    ];

    /// `shared` is the theme of all Kōon apps.
    pub fn mode(self, shared: &ThemeFile) -> Mode {
        match self {
            Self::System => shared.mode(),
            Self::MaterialLight => Mode::Light,
            _ => Mode::Dark,
        }
    }

    /// The seed is `accent`, else the theme's own, else that of the wallpaper.
    pub fn palette(self, accent: Option<Seed>, shared: &ThemeFile) -> Palette {
        let own = match self {
            Self::KoonMidnight => Accent::Indigo,
            Self::StudioAmber => Accent::Amber,
            _ => Accent::Auto,
        };
        let mut palette = accent.map_or(own, Accent::Custom).palette(shared);
        if self == Self::Amoled {
            // Unlit pixels for the large areas; containers shift down one step to match.
            let s = &mut palette.dark;
            s.surface_container_highest = s.surface_container_high;
            s.surface_container_high = s.surface_container_low;
            s.surface_container = s.surface_container_lowest;
            for large in [
                &mut s.surface,
                &mut s.surface_container_low,
                &mut s.surface_container_lowest,
            ] {
                *large = Color::from_rgb_u8(0, 0, 0);
            }
        }
        palette
    }
}

/// The accents offered beside the text field.
pub fn accents() -> Vec<Color> {
    let seeds = Accent::NAMED.into_iter().filter_map(Accent::seed);
    seeds.map(Color::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_theme::contrast;

    #[test]
    fn text_is_readable_in_every_theme_with_any_accent() {
        let shared = ThemeFile::default();
        let accents = Accent::NAMED.into_iter().map(Accent::seed);
        let extremes = [0x00_0000, 0xff_ffff, 0xff_ff00].map(|rgb| Some(Seed::new(rgb)));
        for accent in accents.chain(extremes) {
            for preset in Preset::ALL {
                let palette = preset.palette(accent, &shared);
                for s in [palette.dark, palette.light] {
                    for (text, background) in [
                        (s.on_surface, s.surface),
                        (s.on_surface, s.surface_container_highest),
                        (s.on_surface_variant, s.surface_container),
                        (s.on_primary, s.primary),
                        (s.on_secondary_container, s.secondary_container),
                        (s.inverse_on_surface, s.inverse_surface),
                    ] {
                        let ratio = contrast(text, background);
                        assert!(ratio >= 4.5, "{preset:?} {accent:?}: {ratio:.2}");
                    }
                }
            }
        }
    }

    #[test]
    fn themes_follow_the_shared_one_as_advertised() {
        let green = ThemeFile {
            seed: Some(Seed::new(0x22_c55e)),
            mode: Some(Mode::Light),
            ..ThemeFile::default()
        };
        for follows in [Preset::System, Preset::MaterialDark, Preset::MaterialLight] {
            assert_eq!(follows.palette(None, &green), green.palette());
        }
        let modes = Preset::ALL.map(|preset| preset.mode(&green));
        use Mode::{Dark, Light};
        assert_eq!(modes, [Light, Dark, Light, Dark, Dark, Dark]);

        let black = Color::from_rgb_u8(0, 0, 0);
        let amoled = Preset::Amoled.palette(None, &green).dark;
        assert_eq!(
            (amoled.surface, amoled.primary),
            (black, green.palette().dark.primary)
        );
        for own in [Preset::KoonMidnight, Preset::StudioAmber] {
            assert_ne!(own.palette(None, &green), green.palette(), "{own:?}");
        }
        let accent = Some(Seed::new(0xb8_6a78));
        let palettes = Preset::ALL.map(|preset| preset.palette(accent, &green).dark.primary);
        assert!(palettes.iter().all(|primary| *primary == palettes[0]));
    }
}
