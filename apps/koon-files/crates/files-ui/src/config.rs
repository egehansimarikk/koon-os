//! `~/.config/koon/files.toml`, with koon-shell's settings as the fallback.
//!
//! A missing file, a syntax error or a bad value never stops the program: the
//! default is used for exactly that value, with a warning.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use files_core::devices::DeviceFilter;
use files_core::{SortBy, SortOrder};
use slint::Color;
use toml::{Table, Value};

use crate::theme::{ACCENT_FALLBACK, Radii, ThemeConfig, legible_accent, parse_color};

/// How a new window starts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ViewConfig {
    pub grid: bool,
    pub show_hidden: bool,
    pub sort_by: SortBy,
    pub order: SortOrder,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    pub theme: ThemeConfig,
    pub view: ViewConfig,
    pub devices: DeviceFilter,
}

/// Reads `files.toml`, `shell.toml` and `theme.json` in `dir`
/// (`~/.config/koon`). Returns warnings for the log too.
pub fn load_config(dir: &Path) -> (Config, Vec<String>) {
    let mut reader = Reader { warnings: Vec::new() };
    let shell = reader.table(&dir.join("shell.toml"));
    let files = reader.table(&dir.join("files.toml"));
    let mut config = Config::default();

    // koon-shell's appearance first, then our own on top of it.
    let mut accent = Accent::Auto;
    // With these, koon-shell stops Wayfire from blurring behind any window.
    // Its `blur = true` says nothing about ours.
    let (mut shell_blur, mut shell_performance) = (true, false);
    for (table, own) in [(&shell, false), (&files, true)] {
        let Some(appearance) = reader.section(table, "appearance") else { continue };
        for (key, value) in appearance {
            let theme = &mut config.theme;
            match key.as_str() {
                "glass_opacity" => reader.number(key, value, &mut theme.glass_opacity),
                "blur" if own => reader.boolean(key, value, &mut theme.blur),
                "blur" => reader.boolean(key, value, &mut shell_blur),
                "performance_mode" if !own => {
                    reader.boolean(key, value, &mut shell_performance);
                }
                "font" => reader.string(key, value, &mut theme.font),
                "accent" => reader.parsed(key, value, Accent::parse, &mut accent),
                "folder" if own => {
                    reader.parsed(key, value, |t| parse_color(t).map(Some), &mut theme.folder);
                }
                _ if own => reader.unknown("appearance", key),
                _ => {}
            }
        }
    }
    config.theme.blur &= shell_blur && !shell_performance;
    // Wallpaper palette, then the user's colour, then the neutral fallback.
    config.theme.accent = match accent {
        Accent::Auto => wallpaper_accent(&dir.join("theme.json")).unwrap_or(ACCENT_FALLBACK),
        Accent::Fixed(color) => legible_accent(color),
    };

    for (key, value) in reader.section(&files, "colors").into_iter().flatten() {
        match config.theme.tokens.get_mut(key) {
            Some(token) => reader.parsed(key, value, parse_color, token),
            None => reader.unknown("colors", key),
        }
    }
    for (key, value) in reader.section(&files, "radius").into_iter().flatten() {
        let Radii { sm, tile, md, lg } = &mut config.theme.radii;
        let radius = match key.as_str() {
            "sm" => sm,
            "tile" => tile,
            "md" => md,
            "lg" => lg,
            _ => {
                reader.unknown("radius", key);
                continue;
            }
        };
        let mut wanted = *radius;
        reader.number(key, value, &mut wanted);
        *radius = wanted.clamp(0.0, 32.0);
    }
    for (key, value) in reader.section(&files, "view").into_iter().flatten() {
        let view = &mut config.view;
        match key.as_str() {
            "layout" => reader.parsed(
                key,
                value,
                |t| match t {
                    "list" => Some(false),
                    "grid" => Some(true),
                    _ => None,
                },
                &mut view.grid,
            ),
            "show_hidden" => reader.boolean(key, value, &mut view.show_hidden),
            "sort_by" => reader.parsed(
                key,
                value,
                |t| match t {
                    "name" => Some(SortBy::Name),
                    "size" => Some(SortBy::Size),
                    "modified" => Some(SortBy::Modified),
                    _ => None,
                },
                &mut view.sort_by,
            ),
            "descending" => {
                let mut descending = false;
                reader.boolean(key, value, &mut descending);
                view.order = if descending { SortOrder::Descending } else { SortOrder::Ascending };
            }
            _ => reader.unknown("view", key),
        }
    }
    for (key, value) in reader.section(&files, "devices").into_iter().flatten() {
        match key.as_str() {
            "show_boot" => reader.boolean(key, value, &mut config.devices.show_boot),
            "show_loop" => reader.boolean(key, value, &mut config.devices.show_loop),
            _ => reader.unknown("devices", key),
        }
    }
    for key in files.keys() {
        if !["appearance", "colors", "radius", "view", "devices"].contains(&key.as_str()) {
            reader.warnings.push(format!("files.toml: unknown section [{key}]"));
        }
    }
    (config, reader.warnings)
}

#[derive(Debug, Clone, Copy)]
enum Accent {
    /// From the wallpaper.
    Auto,
    Fixed(Color),
}

impl Accent {
    /// `auto`, a preset of koon-shell or a colour.
    fn parse(text: &str) -> Option<Self> {
        let hex = match text {
            "auto" => return Some(Self::Auto),
            "sky" => "#38bdf8",
            "indigo" => "#818cf8",
            "emerald" => "#34d399",
            "rose" => "#fb7185",
            "amber" => "#fbbf24",
            other => other,
        };
        parse_color(hex).map(Self::Fixed)
    }
}

/// The accent that `koon-wall` took from the wallpaper.
fn wallpaper_accent(path: &Path) -> Option<Color> {
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    parse_color(json.get("accent_hex")?.as_str()?).map(legible_accent)
}

struct Reader {
    warnings: Vec<String>,
}

impl Reader {
    fn table(&mut self, path: &Path) -> Table {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match fs::read_to_string(path).map(|text| text.parse::<Table>()) {
            Ok(Ok(table)) => return table,
            Ok(Err(error)) => {
                self.warnings.push(format!("{name}: {}; using the defaults", error.message()));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => self.warnings.push(format!("{name}: {error}; using the defaults")),
        }
        Table::new()
    }

    fn section<'t>(&mut self, table: &'t Table, name: &str) -> Option<&'t Table> {
        let value = table.get(name)?;
        if value.as_table().is_none() {
            self.warnings.push(format!("[{name}] is not a section"));
        }
        value.as_table()
    }

    fn unknown(&mut self, section: &str, key: &str) {
        self.warnings.push(format!("files.toml: unknown key “{key}” in [{section}]"));
    }

    fn set<T>(&mut self, key: &str, value: &Value, parsed: Option<T>, target: &mut T) {
        match parsed {
            Some(parsed) => *target = parsed,
            None => self.warnings.push(format!("“{key}” can’t be {value}; using the default")),
        }
    }

    fn number(&mut self, key: &str, value: &Value, target: &mut f32) {
        let number = value.as_float().or_else(|| value.as_integer().map(|i| i as f64));
        self.set(key, value, number.filter(|n| n.is_finite()).map(|n| n as f32), target);
    }

    fn boolean(&mut self, key: &str, value: &Value, target: &mut bool) {
        self.set(key, value, value.as_bool(), target);
    }

    fn string(&mut self, key: &str, value: &Value, target: &mut String) {
        self.set(key, value, value.as_str().map(str::to_owned), target);
    }

    fn parsed<T>(
        &mut self,
        key: &str,
        value: &Value,
        parse: impl FnOnce(&str) -> Option<T>,
        target: &mut T,
    ) {
        self.set(key, value, value.as_str().and_then(parse), target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Tokens;

    fn load(files: &[(&str, &str)]) -> (Config, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            fs::write(dir.path().join(name), text).unwrap();
        }
        load_config(dir.path())
    }

    #[test]
    fn no_files_means_defaults_without_warnings() {
        let (config, warnings) = load(&[]);
        assert_eq!(config, Config::default());
        assert_eq!(config.theme.glass_opacity, 0.78);
        assert!(warnings.is_empty());
    }

    #[test]
    fn broken_toml_falls_back() {
        let (config, warnings) = load(&[("files.toml", "[appearance\nglass_opacity = ")]);
        assert_eq!(config, Config::default());
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn a_bad_value_costs_only_itself() {
        let (config, warnings) = load(&[(
            "files.toml",
            "[appearance]\nglass_opacity = \"thick\"\nblur = true\naccent = \"mauve-ish\"\n\
             [colors]\ntext-primary = \"#fff\"\nsurface-hover = \"nope\"\ntypo = \"#fff\"\n\
             [radius]\nmd = 4\nlg = 9000\n[view]\nlayout = \"grid\"\nsort_by = \"size\"\n\
             descending = true\n",
        )]);
        assert_eq!(config.theme.glass_opacity, 0.78);
        assert!(config.theme.blur);
        assert_eq!(config.theme.accent, ACCENT_FALLBACK);
        assert_eq!(config.theme.tokens.text_primary, parse_color("#fff").unwrap());
        assert_eq!(config.theme.tokens.surface_hover, Tokens::default().surface_hover);
        assert_eq!((config.theme.radii.md, config.theme.radii.lg), (4.0, 32.0));
        assert!(config.view.grid);
        assert_eq!(config.view.sort_by, SortBy::Size);
        assert_eq!(config.view.order, SortOrder::Descending);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
    }

    #[test]
    fn the_accent_follows_the_shell() {
        let wall = ("theme.json", r##"{"accent_hex": "#ffcc00"}"##);
        let accent = |files: &[(&str, &str)]| load(files).0.theme.accent;
        let yellow = parse_color("#ffcc00").unwrap();
        let sky = parse_color("#38bdf8").unwrap();
        let sky_shell = ("shell.toml", "[appearance]\naccent = \"sky\"\nglass_opacity = 0.6");
        assert_eq!(accent(&[wall]), yellow);
        assert_eq!(accent(&[wall, sky_shell]), sky);
        assert_eq!(
            accent(&[wall, sky_shell, ("files.toml", "[appearance]\naccent = \"auto\"")]),
            yellow
        );
        // The shell's opacity is used too, and ours wins over it.
        assert_eq!(load(&[sky_shell]).0.theme.glass_opacity, 0.6);
        let own = ("files.toml", "[appearance]\nglass_opacity = 0.9");
        assert_eq!(load(&[sky_shell, own]).0.theme.glass_opacity, 0.9);
        // Keys of the shell that mean nothing here are not reported.
        let shell = ("shell.toml", "[appearance]\nmotion = \"smooth\"\n[dock]\nicon_size = 42");
        assert!(load(&[shell]).1.is_empty());
    }

    /// koon-shell's `blur = true` is about its own surfaces, but switching
    /// blur off there switches it off for every window.
    #[test]
    fn the_glass_needs_our_own_setting_and_a_shell_that_blurs() {
        let blur = |shell: &str, own: &str| {
            let [shell, own] = [shell, own].map(|lines| format!("[appearance]\n{lines}"));
            load(&[("shell.toml", &shell), ("files.toml", &own)]).0.theme.blur
        };
        assert!(!blur("", ""));
        assert!(!blur("blur = true", ""));
        assert!(blur("", "blur = true"));
        assert!(blur("blur = true\nperformance_mode = false", "blur = true"));
        assert!(!blur("blur = false", "blur = true"));
        assert!(!blur("performance_mode = true", "blur = true"));
        assert!(!blur("blur = true", "blur = false"));
    }

    #[test]
    fn hidden_devices_can_be_shown() {
        assert_eq!(load(&[]).0.devices, DeviceFilter::default());
        let own = ("files.toml", "[devices]\nshow_boot = true\nshow_loop = 1\nshow_all = true");
        let (config, warnings) = load(&[own]);
        assert_eq!(config.devices, DeviceFilter { show_boot: true, show_loop: false });
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    /// The example that is shipped must document every key, with its default.
    #[test]
    fn the_example_is_complete_and_equals_the_defaults() {
        let example = include_str!("../../../assets/files.toml");
        // Keys are commented out as `#key = …`, prose as `# …`.
        let active: String = example
            .lines()
            .map(|l| match l.strip_prefix('#') {
                Some(rest) if rest.starts_with(|c: char| c.is_ascii_lowercase()) => rest,
                _ => l,
            })
            .map(|l| format!("{l}\n"))
            .collect();
        let (config, warnings) = load(&[("files.toml", &active)]);
        assert!(warnings.is_empty(), "{warnings:?}");
        let folder = config.theme.folder.take_accent(ACCENT_FALLBACK);
        assert_eq!(
            Config { theme: ThemeConfig { folder, ..config.theme }, ..config },
            Config::default()
        );
        let table: Table = active.parse().unwrap();
        for key in Tokens::KEYS {
            assert!(table["colors"].get(key).is_some(), "{key} is not documented");
        }
    }

    trait TakeAccent {
        fn take_accent(self, accent: Color) -> Self;
    }
    impl TakeAccent for Option<Color> {
        /// The example shows the accent as the folder colour.
        fn take_accent(self, accent: Color) -> Self {
            self.filter(|c| *c != accent)
        }
    }
}
