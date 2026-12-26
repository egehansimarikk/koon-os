//! The accent palette that `koon-wall` shares with programs of other projects,
//! such as Kōon Notes: as `~/.config/koon/theme.json` and as the `ThemeUpdated`
//! signal of `org.koon.Wall`. The apps here follow `theme.toml` (`koon-theme`).

use std::path::PathBuf;

use crate::ThemePalette;

/// `~/.config/koon/theme.json`.
pub fn theme_file() -> PathBuf {
    koon_sys::config_dir().join("koon/theme.json")
}

/// Parses `#rrggbb` / `rrggbb` (and `#rgb`) into its red, green and blue.
pub fn parse_rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    let digits = match h.len() {
        6 => h.to_owned(),
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        _ => return None,
    };
    let v = u32::from_str_radix(&digits, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Parses `theme.json` contents; invalid colours are rejected.
pub fn parse_palette(json: &str) -> Option<ThemePalette> {
    let palette: ThemePalette = serde_json::from_str(json).ok()?;
    [&palette.accent_hex, &palette.surface_hex, &palette.bg_hex]
        .iter()
        .all(|h| parse_rgb(h).is_some())
        .then_some(palette)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_parsing() {
        assert_eq!(parse_rgb("#dbc2ac"), Some([0xdb, 0xc2, 0xac]));
        assert_eq!(parse_rgb("DBC2AC"), Some([0xdb, 0xc2, 0xac]));
        assert_eq!(parse_rgb("#fff"), Some([255; 3]));
        assert_eq!(parse_rgb("#12345"), None);
        assert_eq!(parse_rgb("#zzzzzz"), None);
    }

    #[test]
    fn palette_json_validation() {
        let ok =
            r##"{"accent_hex":"#f97316","surface_hex":"#1c1410","bg_hex":"#120c08","wallpaper":"/w.png"}"##;
        assert_eq!(parse_palette(ok).unwrap().wallpaper, "/w.png");
        let bad = r##"{"accent_hex":"orange","surface_hex":"#1c1410","bg_hex":"#120c08"}"##;
        assert!(parse_palette(bad).is_none());
        assert!(parse_palette("not json").is_none());
    }
}
