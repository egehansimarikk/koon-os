//! Widgets take every colour, radius and font from the `Theme` of all Kōon apps
//! or, where files.toml can change it, from `Look`.

// Helpers outside of #[test] functions may panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

fn sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let files = fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
    files
        .filter(|p| p.extension().is_some_and(|e| e == "slint"))
        .map(|p| {
            let text = fs::read_to_string(&p).unwrap();
            let code: String =
                text.lines().map(|l| format!("{}\n", l.split("//").next().unwrap())).collect();
            (p.file_name().unwrap().to_str().unwrap().to_owned(), code)
        })
        .collect()
}

#[test]
fn no_hardcoded_colours_radii_or_fonts() {
    let sources = sources();
    assert!(sources.len() >= 9);
    for (file, code) in &sources {
        for line in code.lines().map(str::trim) {
            let hex = line
                .split('#')
                .skip(1)
                .any(|rest| rest.chars().take_while(char::is_ascii_hexdigit).count() >= 3);
            assert!(!hex, "{file}: {line}");
            for word in ["rgb(", "rgba(", "hsv(", "Colors.", "white", "black", "Palette"] {
                assert!(!line.contains(word), "{file}: {line}");
            }
            if let Some(value) = line.strip_prefix("border-radius:") {
                let shared = ["Theme.", "Look.", "parent.border-radius", "/ 2"];
                assert!(shared.iter().any(|s| value.contains(s)), "{file}: {line}");
            }
            if line.starts_with("font-size:") {
                assert!(line.contains("Theme.text-"), "{file}: {line}");
            }
            if line.starts_with("default-font-family:") || line.starts_with("font-family:") {
                assert!(line.contains("Theme.mono"), "{file}: {line}");
            }
        }
    }
}

/// What files.toml can change must reach the window.
#[test]
fn every_setting_of_the_look_is_applied() {
    let look = sources().into_iter().find(|(f, _)| f == "look.slint").unwrap().1;
    let rust = include_str!("../src/theme.rs");
    let settings: Vec<&str> = look
        .lines()
        .filter_map(|l| l.trim().strip_prefix("in property"))
        .map(|l| l.split(['>', ':']).nth(1).unwrap().trim())
        .collect();
    assert_eq!(settings.len(), 7);
    for setting in settings {
        let setter = format!("look.set_{}(", setting.replace('-', "_"));
        assert!(rust.contains(&setter), "{setting} is never set");
    }
}
