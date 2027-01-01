//! Locale helpers shared by every component that shows dates.

use std::sync::atomic::{AtomicU8, Ordering};

use chrono::Locale;

/// 0 follows the system, 1 is English, 2 is Turkish.
static LANGUAGE: AtomicU8 = AtomicU8::new(0);

/// The language of the shell's texts: `auto`, `en` or `tr` (`language.ui`).
pub fn set_language(name: &str) {
    let language = match name {
        "en" => 1,
        "tr" => 2,
        _ => 0,
    };
    LANGUAGE.store(language, Ordering::Relaxed);
}

pub fn turkish() -> bool {
    static SYSTEM: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .is_some_and(|v| v.starts_with("tr"))
    });
    match LANGUAGE.load(Ordering::Relaxed) {
        0 => *SYSTEM,
        language => language == 2,
    }
}

/// A text of the shell in the language it speaks.
pub fn text(en: &'static str, tr: &'static str) -> &'static str {
    if turkish() { tr } else { en }
}

/// Functions that give texts in the language of the shell:
/// `texts! { back = "Back", "Geri"; }`.
#[macro_export]
macro_rules! texts {
    ($($(#[$about:meta])* $name:ident = $en:literal, $tr:literal;)*) => {
        $($(#[$about])* pub fn $name() -> &'static str {
            $crate::locale::text($en, $tr)
        })*
    };
}

/// Map `$LC_ALL` / `$LC_TIME` / `$LANG` (e.g. `tr_TR.UTF-8`) to a chrono
/// locale for localised day and month names.
pub fn system_locale() -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .and_then(|v| parse_locale(&v))
        .unwrap_or(Locale::en_US)
}

/// `tr_TR.UTF-8@euro` → `tr_TR`.
pub fn parse_locale(raw: &str) -> Option<Locale> {
    let base = raw.split(['.', '@']).next().unwrap_or_default();
    Locale::try_from(base).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_posix_locale_names() {
        assert_eq!(parse_locale("tr_TR.UTF-8"), Some(Locale::tr_TR));
        assert_eq!(parse_locale("C"), None);
    }
}
