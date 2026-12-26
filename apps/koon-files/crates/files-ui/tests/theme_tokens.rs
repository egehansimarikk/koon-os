//! Widgets take every colour, radius and font from the `Theme` global.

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
                // Tokens, or half the thickness of a bar.
                let pill = value.contains("/ 2") || value.trim() == "2px;";
                assert!(
                    value.contains("Theme.") || value.contains("root.border-radius") || pill,
                    "{file}: {line}"
                );
            }
            if file != "theme.slint" && line.starts_with("font-size:") {
                assert!(line.contains("Theme.text-"), "{file}: {line}");
            }
            if line.starts_with("default-font-family:") || line.starts_with("font-family:") {
                assert!(line.contains("Theme.font-family"), "{file}: {line}");
            }
        }
    }
}

/// Every token must be set from Rust, or it would silently be transparent.
#[test]
fn every_token_is_set() {
    let theme = sources().into_iter().find(|(f, _)| f == "theme.slint").unwrap().1;
    let rust = include_str!("../src/theme.rs");
    let tokens: Vec<&str> = theme
        .lines()
        .filter_map(|l| l.trim().strip_prefix("in property"))
        .map(|l| l.split('>').nth(1).unwrap().trim().trim_end_matches(';'))
        .collect();
    assert!(tokens.len() > 25);
    for token in tokens {
        let setter = format!("theme.set_{}(", token.replace('-', "_"));
        assert!(rust.contains(&setter), "{token} is never set");
        assert!(!token.contains(':'), "{token} has a default in Slint");
    }
}
