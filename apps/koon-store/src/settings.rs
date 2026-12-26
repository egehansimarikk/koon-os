//! What the user can set: theme mode, accent colour, where Flatpaks are
//! installed, the manifest address and whether to look for a new store version. Kept in
//! `$XDG_CONFIG_HOME/koon-store/settings.json`.
//!
//! Loading never fails: a missing file gives the defaults, and a value that is
//! not understood falls back to its default and is reported, so one typo
//! never locks the user out of the store.

use std::path::{Path, PathBuf};

use koon_ipc::ThemePalette;
use koon_m3::appearance::{Colors, Mode};
use serde_json::{Value, json};

use crate::flatpak::Scope;

/// Light, dark, or whatever the desktop uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub const fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == text)
    }

    /// The mode koon-m3 draws with.
    pub const fn mode(self) -> Mode {
        match self {
            Self::System => Mode::System,
            Self::Light => Mode::Light,
            Self::Dark => Mode::Dark,
        }
    }

    pub fn index(self) -> i32 {
        self.mode().index()
    }

    pub fn from_index(index: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.index() == index)
    }
}

/// The seed colour of the theme.
///
/// koon-m3 takes one accent colour, makes it readable on the surfaces of both
/// themes, and tints the surfaces a little towards it (`Surfaces::tinted`).
/// `System` is the wallpaper's accent, as `koon-wall` publishes it; the other
/// seven are presets, none of them the stock Kōon Sky.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Accent {
    #[default]
    System,
    Blue,
    Violet,
    Teal,
    Green,
    Amber,
    Coral,
    Slate,
}

impl Accent {
    pub const ALL: [Self; 8] =
        [Self::System, Self::Blue, Self::Violet, Self::Teal, Self::Green, Self::Amber, Self::Coral, Self::Slate];

    pub const fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Blue => "blue",
            Self::Violet => "violet",
            Self::Teal => "teal",
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Coral => "coral",
            Self::Slate => "slate",
        }
    }

    /// The key of the name in `strings.rs`.
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::System => "accent.system",
            Self::Blue => "accent.blue",
            Self::Violet => "accent.violet",
            Self::Teal => "accent.teal",
            Self::Green => "accent.green",
            Self::Amber => "accent.amber",
            Self::Coral => "accent.coral",
            Self::Slate => "accent.slate",
        }
    }

    /// The seed of a preset; `None` for the wallpaper.
    pub const fn hex(self) -> Option<&'static str> {
        match self {
            Self::System => None,
            Self::Blue => Some("#3b82f6"),
            Self::Violet => Some("#8b5cf6"),
            Self::Teal => Some("#14b8a6"),
            Self::Green => Some("#22c55e"),
            Self::Amber => Some("#f59e0b"),
            Self::Coral => Some("#f4604f"),
            Self::Slate => Some("#64748b"),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == text)
    }

    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index).ok().and_then(|i| Self::ALL.get(i).copied())
    }

    /// The palette koon-m3 builds its colours from.
    pub fn palette(self, wallpaper: &ThemePalette) -> ThemePalette {
        match self.hex() {
            Some(hex) => ThemePalette { accent_hex: hex.to_owned(), ..ThemePalette::default() },
            None => wallpaper.clone(),
        }
    }

    /// The accent and surface colours of both themes.
    pub fn colors(self, wallpaper: &ThemePalette) -> Colors {
        Colors::new(&self.palette(wallpaper))
    }

    /// The colour to show on the swatch of this choice.
    pub fn swatch(self, wallpaper: &ThemePalette) -> String {
        self.hex().map_or_else(|| wallpaper.accent_hex.clone(), str::to_owned)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub mode: ThemeMode,
    pub accent: Accent,
    /// Where Flatpaks are installed. `None` until the user chooses: the store
    /// then picks by where Flathub is set up (`flatpak::Flathub::scope`).
    pub scope: Option<Scope>,
    /// Where `apps-manifest.json` is; empty when not set.
    pub manifest_url: String,
    /// Whether the store looks for a newer Kōon Store on start (on by default).
    /// The "Check now" button works either way.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::default(),
            accent: Accent::default(),
            scope: None,
            manifest_url: String::new(),
            check_updates: true,
        }
    }
}

/// The variable that overrides the manifest address of the settings.
pub const MANIFEST_ENV: &str = "KOON_STORE_MANIFEST_URL";

impl Settings {
    /// `$XDG_CONFIG_HOME/koon-store/settings.json`.
    pub fn file() -> PathBuf {
        koon_sys::config_dir().join("koon-store/settings.json")
    }

    /// The settings in `json`, and what was wrong with it, if anything.
    pub fn parse(json: &str) -> (Self, Option<String>) {
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(json) else {
            return (Self::default(), Some("settings.json is not a JSON object".into()));
        };
        let mut settings = Self::default();
        let mut problems = Vec::new();
        let mut text = |key: &str| match map.get(key) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.trim().to_owned()),
            Some(_) => {
                problems.push(format!("{key} must be text"));
                None
            }
        };
        let (mode, accent, scope, manifest) =
            (text("theme"), text("accent"), text("flatpak_scope"), text("manifest_url"));
        if let Some(mode) = mode {
            match ThemeMode::parse(&mode) {
                Some(mode) => settings.mode = mode,
                None => problems.push(format!("unknown theme {mode:?}")),
            }
        }
        if let Some(accent) = accent {
            match Accent::parse(&accent) {
                Some(accent) => settings.accent = accent,
                None => problems.push(format!("unknown accent {accent:?}")),
            }
        }
        if let Some(scope) = scope {
            match Scope::parse(&scope) {
                // 0.1.x (schema 1) wrote "user" whether or not it had been chosen.
                Some(Scope::User) if map.get("schema").and_then(Value::as_u64) == Some(1) => {}
                Some(scope) => settings.scope = Some(scope),
                None => problems.push(format!("unknown flatpak_scope {scope:?}")),
            }
        }
        settings.manifest_url = manifest.unwrap_or_default();
        match map.get("check_updates") {
            None | Some(Value::Null) => {}
            Some(Value::Bool(on)) => settings.check_updates = *on,
            Some(_) => problems.push("check_updates must be true or false".into()),
        }
        (settings, (!problems.is_empty()).then(|| problems.join("; ")))
    }

    pub fn to_json(&self) -> String {
        let mut value = json!({
            "schema": 2,
            "theme": self.mode.id(),
            "accent": self.accent.id(),
            "manifest_url": self.manifest_url,
            "check_updates": self.check_updates,
        });
        if let Some(scope) = self.scope {
            value["flatpak_scope"] = scope.as_str().into();
        }
        format!("{value:#}\n")
    }

    /// Reads the file; a missing one is not a problem.
    pub fn load(file: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(file) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(e) => (Self::default(), Some(format!("{}: {e}", file.display()))),
        }
    }

    pub async fn save(&self, file: &Path) -> Result<(), String> {
        koon_sys::write_file(file, &self.to_json()).await
    }

    /// The address the manifest is loaded from: the environment's, if set,
    /// else the settings'.
    pub fn manifest_address(&self) -> String {
        std::env::var(MANIFEST_ENV)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| self.manifest_url.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_system_and_leave_the_scope_to_be_detected() {
        let settings = Settings::default();
        assert_eq!(settings.mode, ThemeMode::System);
        assert_eq!(settings.accent, Accent::System);
        assert_eq!(settings.scope, None);
        assert_eq!(settings.manifest_url, "");
        assert!(settings.check_updates, "looking for a new version is on unless it is switched off");
    }

    #[test]
    fn the_update_check_can_be_switched_off_and_a_bad_value_leaves_it_on() {
        let (off, problem) = Settings::parse(r#"{"check_updates":false}"#);
        assert!(!off.check_updates && problem.is_none());
        let (bad, problem) = Settings::parse(r#"{"check_updates":"no"}"#);
        assert!(bad.check_updates);
        assert!(problem.is_some_and(|p| p.contains("check_updates")));
        // Files from before the setting existed keep the default.
        assert!(Settings::parse(r#"{"theme":"dark"}"#).0.check_updates);
    }

    #[test]
    fn settings_round_trip() {
        let settings = Settings {
            mode: ThemeMode::Dark,
            accent: Accent::Amber,
            scope: Some(Scope::System),
            manifest_url: "https://example.org/apps-manifest.json".into(),
            check_updates: false,
        };
        assert_eq!(Settings::parse(&settings.to_json()), (settings, None));
    }

    #[test]
    fn a_scope_counts_as_chosen_only_when_the_user_chose_it() {
        let scope = |json: &str| Settings::parse(json).0.scope;
        assert_eq!(scope(r#"{"schema":2}"#), None);
        assert_eq!(scope(r#"{"schema":2,"flatpak_scope":"user"}"#), Some(Scope::User));
        assert_eq!(scope(r#"{"flatpak_scope":"user"}"#), Some(Scope::User), "written by hand");
        // 0.1.x saved its default with every change; "system" had to be chosen.
        assert_eq!(scope(r#"{"schema":1,"flatpak_scope":"user"}"#), None);
        assert_eq!(scope(r#"{"schema":1,"flatpak_scope":"system"}"#), Some(Scope::System));
        // An unchosen scope stays out of the file, and a chosen "user" survives.
        assert!(!Settings::default().to_json().contains("flatpak_scope"));
        let user = Settings { scope: Some(Scope::User), ..Settings::default() };
        assert_eq!(Settings::parse(&user.to_json()).0, user);
    }

    #[test]
    fn a_bad_value_falls_back_and_is_reported() {
        let (settings, problem) = Settings::parse(
            r#"{"theme":"purple","accent":"violet","flatpak_scope":7,"manifest_url":"https://x.org/m.json","extra":1}"#,
        );
        assert_eq!(settings.mode, ThemeMode::System);
        assert_eq!(settings.accent, Accent::Violet, "the good values are kept");
        assert_eq!(settings.scope, None);
        assert_eq!(settings.manifest_url, "https://x.org/m.json");
        let problem = problem.expect("reported");
        assert!(problem.contains("purple") && problem.contains("flatpak_scope"), "{problem}");
    }

    #[test]
    fn unreadable_files_give_defaults() {
        let (settings, problem) = Settings::parse("{ nope");
        assert_eq!(settings, Settings::default());
        assert!(problem.is_some());
        assert_eq!(Settings::parse("[]").0, Settings::default());
        // Empty object: all defaults, nothing to report.
        assert_eq!(Settings::parse("{}"), (Settings::default(), None));
    }

    #[tokio::test]
    async fn saving_and_loading_use_the_file() {
        let tmp = crate::cache::testutil::TempDir::new();
        let file = tmp.path().join("koon-store/settings.json");
        assert_eq!(Settings::load(&file), (Settings::default(), None));
        let settings = Settings { accent: Accent::Teal, ..Settings::default() };
        settings.save(&file).await.expect("saved");
        assert_eq!(Settings::load(&file), (settings, None));
    }

    #[test]
    fn choices_have_stable_names_and_indices() {
        for (i, accent) in Accent::ALL.into_iter().enumerate() {
            assert_eq!(Accent::parse(accent.id()), Some(accent));
            assert_eq!(Accent::from_index(i32::try_from(i).expect("small")), Some(accent));
        }
        assert_eq!(Accent::from_index(99), None);
        assert_eq!(Accent::from_index(-1), None);
        for mode in ThemeMode::ALL {
            assert_eq!(ThemeMode::parse(mode.id()), Some(mode));
            assert_eq!(ThemeMode::from_index(mode.index()), Some(mode));
        }
        assert_eq!(ThemeMode::from_index(7), None);
    }

    #[test]
    fn every_preset_is_a_distinct_colour_that_is_not_the_stock_sky() {
        let wallpaper = ThemePalette::default();
        let mut seen = vec![];
        for accent in Accent::ALL.into_iter().filter(|a| a.hex().is_some()) {
            let hex = accent.hex().expect("a preset");
            assert!(koon_ipc::palette::parse_rgb(hex).is_some(), "{hex}");
            assert_ne!(hex, ThemePalette::DEFAULT_ACCENT);
            let colors = accent.colors(&wallpaper);
            assert!(!seen.contains(&colors.dark.accent), "{accent:?} repeats a colour");
            seen.push(colors.dark.accent);
            // The surfaces are tinted by the seed, so the theme is not the stock one.
            assert_ne!(colors.dark.surfaces, koon_m3::appearance::Surfaces::dark(), "{accent:?}");
            assert_ne!(colors.light.surfaces, koon_m3::appearance::Surfaces::light(), "{accent:?}");
        }
        assert_eq!(seen.len(), 7);
    }

    #[test]
    fn the_system_choice_follows_the_wallpaper() {
        let orange = ThemePalette { accent_hex: "#f97316".into(), ..ThemePalette::default() };
        assert_eq!(Accent::System.colors(&orange), Colors::new(&orange));
        assert_ne!(Accent::System.colors(&orange), Accent::System.colors(&ThemePalette::default()));
        assert_eq!(Accent::System.swatch(&orange), "#f97316");
        assert_eq!(Accent::Violet.swatch(&orange), "#8b5cf6");
        // A preset ignores the wallpaper.
        assert_eq!(Accent::Violet.colors(&orange), Accent::Violet.colors(&ThemePalette::default()));
    }

    #[test]
    fn the_theme_mode_maps_to_koon_m3() {
        assert_eq!(ThemeMode::System.mode(), Mode::System);
        assert_eq!(ThemeMode::Light.mode(), Mode::Light);
        assert_eq!(ThemeMode::Dark.mode(), Mode::Dark);
    }
}
