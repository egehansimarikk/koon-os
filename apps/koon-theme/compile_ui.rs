// Compiles the windows of an app. A build script takes it in with `include!`.

/// `root` may import `@koon-theme`, the look of all Kōon apps, `@koon`, the
/// pages that koon-m3 adds to it, and `@koon-shell`, what the programs of the
/// desktop shell share.
#[allow(dead_code)]
fn compile_ui(root: &str) {
    compile_ui_with(root, |config| config);
}

/// The same with settings that only one app needs.
fn compile_ui_with(
    root: &str,
    adjust: impl FnOnce(slint_build::CompilerConfiguration) -> slint_build::CompilerConfiguration,
) {
    let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|folder| folder.join("koon-theme/ui").is_dir())
        .expect("the app is in the workspace of the Kōon apps");
    let libraries = [
        ("koon-theme".to_owned(), apps.join("koon-theme/ui/koon-theme.slint")),
        ("koon".to_owned(), apps.join("koon-apps/crates/koon-m3/ui")),
        ("koon-shell".to_owned(), apps.join("koon-shell/crates/koon-core/ui")),
    ];
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(libraries.into())
        .with_style("fluent".into())
        // Tests find elements by their accessible labels.
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    slint_build::compile_with_config(root, adjust(config)).expect("the Slint UI compiles");
}
