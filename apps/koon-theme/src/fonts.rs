//! The fonts of the apps. None is bundled: each program takes the first one of
//! a list that is installed, or else what the system prefers.

use std::cell::OnceCell;

use slint::SharedString;
use slint::fontique_012::fontique::GenericFamily;
use slint::fontique_012::shared_collection;

/// For text without a `font-family`. The variable build of Inter has a name of
/// its own.
const UI: [&str; 2] = ["Inter", "Inter Variable"];
/// For logs and for numbers that change.
const MONO: [&str; 2] = ["JetBrains Mono", "JetBrainsMono Nerd Font"];

/// Chooses the font of all text without a `font-family`: `preferred` if it is
/// not empty and installed. Call it before the first window is made. Returns
/// whether the preferred font is there.
pub fn init(preferred: &str) -> bool {
    let preferred = preferred.trim();
    let mut fonts = shared_collection();
    let wanted = if preferred.is_empty() { None } else { fonts.family_id(preferred) };
    if let Some(first) = wanted.or_else(|| UI.iter().find_map(|name| fonts.family_id(name))) {
        let others: Vec<_> =
            fonts.generic_families(GenericFamily::SystemUi).filter(|f| *f != first).collect();
        fonts.set_generic_families(GenericFamily::SystemUi, std::iter::once(first).chain(others));
    }
    preferred.is_empty() || wanted.is_some()
}

thread_local! {
    static MONO_FONT: OnceCell<SharedString> = const { OnceCell::new() };
}

/// Chooses `Theme.mono`: `preferred` if it is installed. Call it before the
/// first window is made.
pub fn init_mono(preferred: &str) {
    let mut fonts = shared_collection();
    let wanted = Some(preferred.trim()).filter(|name| !name.is_empty());
    if let Some(id) = wanted.and_then(|name| fonts.family_id(name))
        && let Some(name) = fonts.family_name(id)
    {
        let name = SharedString::from(name);
        let _ = MONO_FONT.with(|font| font.set(name));
    }
}

/// The font for `Theme.mono`. Slint takes names of installed fonts only, so
/// `monospace` would be the same font as all other text.
pub fn mono() -> SharedString {
    MONO_FONT.with(|font| font.get_or_init(find_mono).clone())
}

fn find_mono() -> SharedString {
    let mut fonts = shared_collection();
    let installed = MONO.iter().find_map(|name| fonts.family_id(name));
    let system = installed.or_else(|| fonts.generic_families(GenericFamily::Monospace).next());
    system.and_then(|id| fonts.family_name(id).map(SharedString::from)).unwrap_or_default()
}
