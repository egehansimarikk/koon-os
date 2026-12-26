//! Compiles `ui/main.slint`. `@koon-theme` has the look of all Kōon
//! apps, `@koon` the pages of these.

fn main() {
    let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let libraries = [
        ("koon".to_owned(), apps.join("koon-apps/crates/koon-m3/ui")),
        ("koon-theme".to_owned(), apps.join("koon-theme/ui/koon-theme.slint")),
    ];
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(libraries.into())
        // The software renderer is the fallback of koon-m3's runtime, and the
        // Fluent style is the one koon-apps builds against.
        .with_style("fluent".into())
        // The UI tests find elements by their accessible labels.
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    slint_build::compile_with_config("ui/main.slint", config).expect("the Slint UI compiles");
}
