//! Native palette fan-out. Only the panel in a Koon session owns these files.
use crate::{
    atomic,
    config::{Config, config_home},
    impulse::Options,
};
use koon_theme::{
    Mode, Palette, Scheme, Seed, ThemeFile,
    scheme::{Variant, harmonized},
};
use std::{io, path::Path, process::Command};

pub fn palette(config: &Config, theme: &ThemeFile) -> Palette {
    let opts = &config.impulse;
    let accent = config.appearance.accent;
    if !opts.enabled("appearance.wallpaperTheming.enableAppsAndShell") {
        return accent.palette(&ThemeFile::default());
    }
    let Some(seed) = opts
        .text("appearance.palette.accentColor")
        .parse::<Seed>()
        .ok()
        .or_else(|| accent.seed())
        .or(theme.seed)
    else {
        return theme.palette();
    };
    let variant = match opts.text("appearance.palette.type") {
        "scheme-neutral" => Variant::Neutral,
        "scheme-expressive" => Variant::Expressive,
        "scheme-content" => Variant::Content,
        "scheme-fidelity" => Variant::Fidelity,
        "scheme-monochrome" => Variant::Monochrome,
        "scheme-fruit-salad" => Variant::FruitSalad,
        "scheme-rainbow" => Variant::Rainbow,
        "scheme-tonal-spot" => Variant::TonalSpot,
        _ => {
            return ThemeFile {
                seed: Some(seed),
                ..theme.clone()
            }
            .palette();
        }
    };
    Palette::with_variant(seed, variant)
}

fn hex(c: slint::Color) -> String {
    Seed::from(c).to_string()
}

/// The sixteen colours that are brought into harmony with the accent.
const DARK: [u32; 16] = [
    0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984, 0x928374,
    0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
];
const LIGHT: [u32; 16] = [
    0xfdf9f3, 0xff6188, 0xa9dc76, 0xfc9867, 0xffd866, 0xf47fd4, 0x78dce8, 0x333034, 0x121212,
    0xff6188, 0xa9dc76, 0xfc9867, 0xffd866, 0xf47fd4, 0x78dce8, 0x333034,
];

fn terminal(s: &Scheme, dark: bool, opts: &Options) -> String {
    let param = |key: &str| {
        opts.number(&format!(
            "appearance.wallpaperTheming.terminalGenerationProps.{key}"
        ))
    };
    let harmony = param("harmony").clamp(0., 1.);
    let most = param("harmonizeThreshold").clamp(0., 180.);
    let boost = param("termFgBoost").clamp(0., 1.);
    let boost = if dark { 1. + boost } else { 1. - boost };
    let mut colors = if dark { DARK } else { LIGHT }.map(|rgb| {
        let color = Seed::new(rgb).into();
        if opts.text("appearance.palette.type") == "scheme-monochrome" {
            return color;
        }
        harmonized(color, s.primary, harmony, most, boost)
    });
    colors[0] = s.surface_container_low;
    colors[15] = s.on_surface;
    let mut out = String::from("# Made by Kōon from the palette of the desktop.\n");
    let mut line = |name: &str, color: slint::Color| {
        out.push_str(&format!("{name} {}\n", hex(color)));
    };
    for (i, color) in colors.into_iter().enumerate() {
        line(&format!("color{i}"), color);
    }
    for (name, color) in [
        ("background", colors[0]),
        ("foreground", colors[7]),
        ("cursor", colors[7]),
        ("cursor_text_color", colors[0]),
        ("selection_background", s.on_secondary_container),
        ("selection_foreground", s.secondary_container),
        ("active_tab_background", s.primary),
        ("active_tab_foreground", s.on_primary),
        ("inactive_tab_background", s.surface_container_high),
        ("inactive_tab_foreground", s.on_surface_variant),
        ("tab_bar_background", colors[0]),
        ("active_border_color", s.primary),
        ("inactive_border_color", s.outline_variant),
        // The roles themselves, for a prompt: the greys at the end.
        ("color232", s.on_primary),
        ("color233", s.on_primary_container),
        ("color234", s.on_secondary),
        ("color235", s.on_secondary_container),
        ("color236", s.on_tertiary),
        ("color237", s.on_tertiary_container),
        ("color238", s.on_error),
        ("color239", s.on_error_container),
        ("color240", s.on_primary),
        ("color243", s.primary),
        ("color244", s.error),
        ("color245", s.outline_variant),
        ("color248", s.error_container),
        ("color249", s.error),
        ("color250", s.tertiary_container),
        ("color251", s.tertiary),
        ("color252", s.secondary_container),
        ("color253", s.secondary),
        ("color254", s.primary_container),
        ("color255", s.primary),
    ] {
        line(name, color);
    }
    out
}

/// `fuzzel`, which picks from the clipboard and among programs without Kōon's
/// own.
fn fuzzel(s: &Scheme, font: &str) -> String {
    let rgba = |color: slint::Color, alpha: &str| format!("{}{alpha}", &hex(color)[1..]);
    let font = if font.is_empty() { "sans-serif" } else { font };
    let mut out = format!(
        "# Made by Kōon from the palette of the desktop.\n\
         font={font}:weight=medium\nlayer=overlay\n[border]\nradius=17\nwidth=1\n[colors]\n"
    );
    for (name, color, alpha) in [
        ("background", s.surface, "ff"),
        ("text", s.on_surface, "ff"),
        ("prompt", s.on_surface_variant, "ff"),
        ("input", s.on_surface, "ff"),
        ("selection", s.surface_container_highest, "ff"),
        ("selection-text", s.on_surface_variant, "ff"),
        ("border", s.surface_container_highest, "dd"),
        ("match", s.primary, "ff"),
        ("selection-match", s.primary, "ff"),
    ] {
        out.push_str(&format!("{name}={}\n", rgba(color, alpha)));
    }
    out
}

/// What is different in GTK 4: the shapes, and a few colours for them.
const GTK4: &str = include_str!("theme_sync/gtk4.css");

fn gtk(s: &Scheme) -> String {
    let mut out = String::new();
    for (name, color) in [
        ("accent_color", s.primary),
        ("accent_bg_color", s.primary),
        ("accent_fg_color", s.on_primary),
        ("destructive_color", s.error),
        ("destructive_bg_color", s.error_container),
        ("destructive_fg_color", s.on_error_container),
        ("error_color", s.error),
        ("error_bg_color", s.error_container),
        ("error_fg_color", s.on_error_container),
        ("success_color", s.success),
        ("success_bg_color", s.success_container),
        ("success_fg_color", s.on_success_container),
        ("warning_color", s.warning),
        ("warning_bg_color", s.warning_container),
        ("warning_fg_color", s.on_warning_container),
        ("window_bg_color", s.surface),
        ("window_fg_color", s.on_surface),
        ("view_bg_color", s.surface_container_lowest),
        ("view_fg_color", s.on_surface),
        ("headerbar_bg_color", s.surface_container),
        ("headerbar_backdrop_color", s.surface_container),
        ("headerbar_fg_color", s.on_surface),
        ("card_bg_color", s.surface_container),
        ("card_fg_color", s.on_surface),
        ("sidebar_bg_color", s.surface),
        ("sidebar_backdrop_color", s.surface),
        ("sidebar_border_color", s.surface),
        ("sidebar_fg_color", s.on_surface),
        ("sidebar_row_active_bg_color", s.secondary_container),
        ("sidebar_row_active_fg_color", s.on_secondary_container),
        ("secondary_sidebar_bg_color", s.surface_container_low),
        ("secondary_sidebar_backdrop_color", s.surface_container_low),
        ("secondary_sidebar_fg_color", s.on_surface_variant),
        ("overview_bg_color", s.surface_container_lowest),
        ("overview_fg_color", s.on_surface),
        ("popover_bg_color", s.surface_container_highest),
        ("popover_fg_color", s.on_surface),
        ("dialog_bg_color", s.surface_container_high),
        ("dialog_fg_color", s.on_surface),
        ("thumbnail_bg_color", s.surface_container_high),
        ("thumbnail_fg_color", s.on_surface),
        ("theme_bg_color", s.surface),
        ("theme_fg_color", s.on_surface),
        ("theme_selected_bg_color", s.primary),
        ("theme_selected_fg_color", s.on_primary),
        ("inverse_surface", s.inverse_surface),
        ("inverse_on_surface", s.inverse_on_surface),
        ("inverse_primary", s.inverse_primary),
        ("surface_container_highest", s.surface_container_highest),
        ("surface_variant", s.surface_container_high),
        ("on_surface_variant", s.on_surface_variant),
        ("outline", s.outline),
    ] {
        out.push_str(&format!("@define-color {name} {};\n", hex(color)));
    }
    for (name, color, alpha) in [
        ("accent_hover_color", "accent_color", 0.08),
        ("accent_active_color", "accent_color", 0.1),
        ("accent_vibrant_hover_color", "accent_color", 0.18),
        ("accent_vibrant_active_color", "accent_color", 0.2),
        ("popover_fg_hover_color", "popover_fg_color", 0.08),
    ] {
        out.push_str(&format!("@define-color {name} alpha(@{color}, {alpha});\n"));
    }
    out
}

/// The settings of editors like Visual Studio Code, for the extension Material
/// Code. Only for who has the colour in there.
fn editors(home: &Path, color: slint::Color) -> io::Result<()> {
    for name in [
        "Code",
        "VSCodium",
        "Code - OSS",
        "Code - Insiders",
        "Cursor",
        "Antigravity",
        "Windsurf",
    ] {
        let path = home.join(name).join("User/settings.json");
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        if with_color(&old, &hex(color)).is_some_and(|new| new != old) {
            let change = |old: Option<&str>| {
                let old = old.unwrap_or_default();
                Ok(with_color(old, &hex(color)).unwrap_or_else(|| old.into()))
            };
            atomic::edit(&path, change, || Ok(()))?;
        }
    }
    Ok(())
}

/// None: it is not in there. The rest of the file, comments too, stays.
fn with_color(json: &str, color: &str) -> Option<String> {
    let key = "\"material-code.primaryColor\"";
    let after = json.find(key)? + key.len();
    let open = after + json[after..].find('"')?;
    if json[after..open].trim() != ":" {
        return None;
    }
    let close = open + 1 + json[open + 1..].find('"')?;
    Some(format!("{}{color}{}", &json[..=open], &json[close..]))
}

fn qt(s: &Scheme) -> String {
    let mut out = String::from("[General]\nName=Koon\n");
    for (group, bg) in [
        ("Window", s.surface),
        ("View", s.surface_container_lowest),
        ("Button", s.surface_container),
        ("Selection", s.primary),
        ("Tooltip", s.surface_container_high),
    ] {
        out.push_str(&format!("[Colors:{group}]\n"));
        for (name, c) in [
            ("BackgroundNormal", bg),
            (
                "ForegroundNormal",
                if group == "Selection" {
                    s.on_primary
                } else {
                    s.on_surface
                },
            ),
            ("BackgroundAlternate", s.surface_container_high),
            ("DecorationFocus", s.primary),
            ("DecorationHover", s.secondary),
            ("ForegroundLink", s.primary),
        ] {
            out.push_str(&format!("{name}={},{},{}\n", c.red(), c.green(), c.blue()));
        }
    }
    out
}

fn managed(path: &Path, data: String) -> io::Result<()> {
    atomic::edit(path, |_| Ok(data), || Ok(()))
}

fn include(path: &Path, line: &str, enabled: bool, first: bool) -> io::Result<()> {
    if !enabled && !path.exists() {
        return Ok(());
    }
    atomic::edit(
        path,
        |old| {
            let old = old.unwrap_or_default();
            if old.lines().any(|s| s == line) == enabled {
                return Ok(old.into());
            }
            if !enabled {
                return Ok(old.replace(&format!("{line}\n"), ""));
            }
            if first {
                Ok(format!("{line}\n{old}"))
            } else {
                Ok(format!("{old}\n{line}\n"))
            }
        },
        || Ok(()),
    )
}

pub fn apply(opts: &Options, palette: &Palette, mode: Mode) -> io::Result<()> {
    if std::env::var("XDG_CURRENT_DESKTOP").as_deref() != Ok("Koon")
        || std::env::var_os("KOON_OWNS_SESSION").is_none()
    {
        return Ok(());
    }
    let home = config_home();
    let light = mode == Mode::Light;
    let scheme = if light { &palette.light } else { &palette.dark };
    let active = opts.enabled("appearance.wallpaperTheming.enableAppsAndShell");
    let kitty = active && opts.enabled("appearance.wallpaperTheming.enableTerminal");
    let kitty_theme = home.join("kitty/koon-generated.conf");
    let dark =
        !light || opts.enabled("appearance.wallpaperTheming.terminalGenerationProps.forceDarkMode");
    let term = if dark { &palette.dark } else { scheme };
    let colors = terminal(term, dark, opts);
    let changed = std::fs::read_to_string(&kitty_theme).ok().as_ref() != Some(&colors);
    if kitty && changed {
        managed(&kitty_theme, colors)?;
    }
    include(
        &home.join("kitty/kitty.conf"),
        "include koon-generated.conf",
        kitty,
        false,
    )?;
    for v in ["gtk-3.0", "gtk-4.0"] {
        let dir = home.join(v);
        if active {
            let shapes = if v == "gtk-4.0" { GTK4 } else { "" };
            managed(&dir.join("koon-generated.css"), gtk(scheme) + shapes)?;
        }
        include(
            &dir.join("gtk.css"),
            "@import url(\"koon-generated.css\");",
            active,
            true,
        )?;
    }
    let menu = home.join("fuzzel/koon-generated.ini");
    if active {
        managed(&menu, fuzzel(scheme, opts.text("appearance.fonts.main")))?;
        editors(&home, scheme.primary)?;
    }
    include(
        &home.join("fuzzel/fuzzel.ini"),
        &format!("include={}", menu.display()),
        active,
        true,
    )?;
    if active && opts.enabled("appearance.wallpaperTheming.enableQtApps") {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| {
                std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                    .join(".local/share")
            });
        managed(&data.join("color-schemes/Koon.colors"), qt(scheme))?;
        let dir = home.join("qt6ct");
        let colors = dir.join("colors/Koon.conf");
        let roles = [
            scheme.on_surface,
            scheme.surface_container,
            scheme.surface_bright,
            scheme.surface_container_high,
            scheme.surface_dim,
            scheme.outline,
            scheme.on_surface,
            scheme.on_surface,
            scheme.on_surface,
            scheme.surface_container_lowest,
            scheme.surface,
            scheme.surface_dim,
            scheme.primary,
            scheme.on_primary,
            scheme.primary,
            scheme.tertiary,
            scheme.surface_container,
            scheme.surface,
            scheme.inverse_surface,
            scheme.inverse_on_surface,
            scheme.on_surface_variant,
            scheme.primary,
        ];
        let list = roles
            .iter()
            .map(|c| format!("#ff{:06x}", Seed::from(*c).rgb()))
            .collect::<Vec<_>>()
            .join(", ");
        managed(
            &colors,
            format!(
                "[ColorScheme]\nactive_colors={list}\ninactive_colors={list}\ndisabled_colors={list}\n"
            ),
        )?;
        atomic::edit(
            &dir.join("qt6ct.conf"),
            |old| {
                let old = old.unwrap_or_default();
                let path = colors.to_string_lossy();
                if crate::hyprland::get(old, "Appearance", "color_scheme_path")
                    .is_some_and(|v| !v.is_empty() && v != path)
                {
                    return Ok(old.into());
                }
                let cfg = crate::hyprland::set(old, "Appearance", "color_scheme_path", &path);
                Ok(crate::hyprland::set(
                    &cfg,
                    "Appearance",
                    "custom_palette",
                    "true",
                ))
            },
            || Ok(()),
        )?;
    } else {
        let dir = home.join("qt6ct");
        let config = dir.join("qt6ct.conf");
        if config.try_exists()? {
            atomic::edit(
                &config,
                |old| {
                    let old = old.unwrap_or_default();
                    let managed = dir.join("colors/Koon.conf");
                    if crate::hyprland::get(old, "Appearance", "color_scheme_path").as_deref()
                        != managed.to_str()
                        || !managed.is_file()
                    {
                        return Ok(old.into());
                    }
                    Ok(crate::hyprland::set(
                        old,
                        "Appearance",
                        "custom_palette",
                        "false",
                    ))
                },
                || Ok(()),
            )?;
        }
    }
    // The GTK Settings portal follows this preference. Do not replace the
    // portal backend or change the preference when following the desktop.
    if active && mode != Mode::System {
        let pref = if light { "prefer-light" } else { "prefer-dark" };
        if !Command::new("gsettings")
            .args(["set", "org.gnome.desktop.interface", "color-scheme", pref])
            .status()?
            .success()
        {
            return Err(io::Error::other("color-scheme"));
        }
    }
    if kitty && changed {
        // Only signal terminals in our own compositor session.
        if let Ok(instance) = std::env::var("HYPRLAND_INSTANCE_SIGNATURE") {
            let expected = format!("HYPRLAND_INSTANCE_SIGNATURE={instance}");
            for entry in std::fs::read_dir("/proc")?.flatten() {
                let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() else {
                    continue;
                };
                if pid <= 1
                    || std::fs::read_to_string(entry.path().join("comm"))
                        .as_deref()
                        .ok()
                        != Some("kitty\n")
                {
                    continue;
                }
                if std::fs::read(entry.path().join("environ"))
                    .is_ok_and(|e| e.split(|b| *b == 0).any(|v| v == expected.as_bytes()))
                {
                    let _ = Command::new("kill")
                        .args(["-USR1", &pid.to_string()])
                        .status();
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_theme::scheme::contrast;

    #[test]
    fn a_terminal_is_readable_and_keeps_its_hues() {
        let palette = Palette::with_variant(Seed::new(0x38_bdf8), Variant::TonalSpot);
        for (scheme, dark) in [(&palette.dark, true), (&palette.light, false)] {
            let text = terminal(scheme, dark, &Options::default());
            let color = |name: &str| -> slint::Color {
                let line = text
                    .lines()
                    .find_map(|l| l.strip_prefix(name)?.strip_prefix(' '));
                line.unwrap().parse::<Seed>().unwrap().into()
            };
            let seen = contrast(color("foreground"), color("background"));
            assert!(seen >= 4.5, "{seen} dark {dark}");
            assert_ne!(color("color1"), color("color2"));
            assert_eq!(color("color255"), scheme.primary);
        }
    }

    #[test]
    fn the_shapes_name_only_colours_that_are_there() {
        let colors = gtk(&Palette::with_variant(Seed::FALLBACK, Variant::TonalSpot).dark);
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        for name in GTK4.split('@').skip(1) {
            let name = &name[..name.find(|c| !word(c)).unwrap()];
            assert!(colors.contains(&format!("@define-color {name} ")), "{name}");
        }
    }

    #[test]
    fn an_editor_gets_the_colour_if_it_asks_for_it() {
        let old = "{\n  // mine\n  \"material-code.primaryColor\" : \"#111111\",\n  \"a\": 1\n}";
        let new = with_color(old, "#abcdef").unwrap();
        assert_eq!(new, old.replace("#111111", "#abcdef"));
        assert_eq!(with_color("{\"a\": \"b\"}", "#abcdef"), None);
    }
}
