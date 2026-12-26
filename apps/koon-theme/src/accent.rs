//! `accent` in `shell.toml` and `files.toml`: where the palette's seed is from.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{Palette, Seed, ThemeFile};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Accent {
    /// The seed in `theme.toml`, which `koon-wall` takes from the wallpaper.
    #[default]
    Auto,
    Sky,
    Indigo,
    Emerald,
    Rose,
    Amber,
    Custom(Seed),
}

impl Accent {
    /// Everything with a name.
    pub const NAMED: [Self; 6] =
        [Self::Auto, Self::Sky, Self::Indigo, Self::Emerald, Self::Rose, Self::Amber];

    /// The seed that replaces the one of the wallpaper; `None` for `Auto`.
    pub fn seed(self) -> Option<Seed> {
        Some(match self {
            Self::Auto => return None,
            Self::Sky => Seed::new(0x5f_8ea8),
            Self::Indigo => Seed::new(0x73_77b5),
            Self::Emerald => Seed::new(0x4f_9b7c),
            Self::Rose => Seed::new(0xb8_6a78),
            Self::Amber => Seed::new(0xb5_8a3c),
            Self::Custom(seed) => seed,
        })
    }

    /// The palette with this accent. The style is always that of `theme`.
    pub fn palette(self, theme: &ThemeFile) -> Palette {
        match self.seed() {
            Some(seed) => ThemeFile { seed: Some(seed), ..theme.clone() }.palette(),
            None => theme.palette(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Sky => "sky",
            Self::Indigo => "indigo",
            Self::Emerald => "emerald",
            Self::Rose => "rose",
            Self::Amber => "amber",
            Self::Custom(_) => "",
        }
    }
}

/// As it is written in the settings.
impl fmt::Display for Accent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Custom(seed) => seed.fmt(f),
            named => f.write_str(named.name()),
        }
    }
}

/// The text names no accent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownAccent(String);

impl fmt::Display for UnknownAccent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = "auto, sky, indigo, emerald, rose, amber or #rrggbb";
        write!(f, "unknown accent \"{}\": expected {names}", self.0)
    }
}

impl std::error::Error for UnknownAccent {}

impl FromStr for Accent {
    type Err = UnknownAccent;

    fn from_str(text: &str) -> Result<Self, UnknownAccent> {
        let text = text.trim();
        let named = Self::NAMED.into_iter().find(|accent| accent.name() == text);
        named.or_else(|| text.parse().ok().map(Self::Custom)).ok_or_else(|| UnknownAccent(text.to_owned()))
    }
}

impl TryFrom<String> for Accent {
    type Error = UnknownAccent;

    fn try_from(text: String) -> Result<Self, UnknownAccent> {
        text.parse()
    }
}

impl From<Accent> for String {
    fn from(accent: Accent) -> Self {
        accent.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Style;

    #[test]
    fn is_written_as_it_is_read() {
        let custom = Accent::Custom(Seed::new(0x12_34ab));
        for accent in Accent::NAMED.into_iter().chain([custom]) {
            assert_eq!(accent.to_string().parse(), Ok(accent));
        }
        assert_eq!(custom.to_string(), "#1234ab");
        for bad in ["", "Sky", "mauve-ish", "#12"] {
            assert!(bad.parse::<Accent>().is_err(), "{bad}");
        }
    }

    #[test]
    fn replaces_the_seed_of_the_wallpaper_but_not_the_style() {
        let wallpaper = Seed::new(0x22_aa44);
        let theme = ThemeFile { seed: Some(wallpaper), style: Some(Style::Vibrant), ..Default::default() };
        assert_eq!(Accent::Auto.palette(&theme), theme.palette());
        let rose = Accent::Rose.seed().unwrap();
        assert_eq!(Accent::Rose.palette(&theme), Palette::new(rose, Style::Vibrant));
        // No wallpaper yet: the accent is still a colour, not charcoal.
        assert_eq!(Accent::Rose.palette(&ThemeFile::default()), Palette::new(rose, Style::Tonal));
    }

    #[test]
    fn no_preset_is_grey() {
        assert!(Accent::NAMED.into_iter().filter_map(Accent::seed).all(|seed| !seed.is_grey()));
    }
}
