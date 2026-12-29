//! Native palette fan-out. Only the panel in a Koon session owns these files.
use crate::{
    atomic,
    config::{Config, config_home},
    impulse::Options,
};
use koon_theme::{Mode, Palette, Scheme, Seed, ThemeFile, scheme::Variant};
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

fn terminal(s: &Scheme, opts: &Options) -> String {
    let param = |key: &str| {
        opts.number(&format!(
            "appearance.wallpaperTheming.terminalGenerationProps.{key}"
        )) as f32
    };
    let harmony = param("harmony").clamp(0., 1.);
    let threshold = param("harmonizeThreshold").clamp(0., 255.);
    let fg = s
        .on_surface
        .mix(&s.on_primary_container, param("termFgBoost").clamp(0., 1.));
    let mut out = format!(
        "background {}\nforeground {}\ncursor {}\ncursor_text_color {}\nselection_background {}\nselection_foreground {}\n",
        hex(s.surface),
        hex(fg),
        hex(s.primary),
        hex(s.on_primary),
        hex(s.secondary_container),
        hex(s.on_secondary_container)
    );
    let ansi = [
        s.surface_container,
        s.error,
        s.success,
        s.warning,
        s.primary,
        s.tertiary,
        s.secondary,
        s.on_surface,
    ];
    for (i, c) in ansi.into_iter().enumerate() {
        let distance = c
            .red()
            .abs_diff(s.primary.red())
            .max(c.blue().abs_diff(s.primary.blue()))
            .max(c.green().abs_diff(s.primary.green()));
        let color = if (distance as f32) < threshold && (1..7).contains(&i) {
            c.mix(&s.primary, 1. - harmony * 0.25)
        } else {
            c
        };
        out.push_str(&format!(
            "color{i} {}\ncolor{} {}\n",
            hex(color),
            i + 8,
            hex(color.mix(&fg, 0.74))
        ));
    }
    out
}

fn gtk(s: &Scheme) -> String {
    let mut out = String::new();
    for (name, color) in [
        ("accent_color", s.primary),
        ("accent_bg_color", s.primary),
        ("accent_fg_color", s.on_primary),
        ("window_bg_color", s.surface),
        ("window_fg_color", s.on_surface),
        ("view_bg_color", s.surface_container_lowest),
        ("view_fg_color", s.on_surface),
        ("headerbar_bg_color", s.surface_container),
        ("headerbar_fg_color", s.on_surface),
        ("card_bg_color", s.surface_container_high),
        ("card_fg_color", s.on_surface),
        ("theme_bg_color", s.surface),
        ("theme_fg_color", s.on_surface),
        ("theme_selected_bg_color", s.primary),
        ("theme_selected_fg_color", s.on_primary),
    ] {
        out.push_str(&format!("@define-color {name} {};\n", hex(color)));
    }
    out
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
    let term = if opts.enabled("appearance.wallpaperTheming.terminalGenerationProps.forceDarkMode")
    {
        &palette.dark
    } else {
        scheme
    };
    let colors = terminal(term, opts);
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
            managed(&dir.join("koon-generated.css"), gtk(scheme))?;
        }
        include(
            &dir.join("gtk.css"),
            "@import url(\"koon-generated.css\");",
            active,
            true,
        )?;
    }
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
