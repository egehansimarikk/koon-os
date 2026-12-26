fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        // The tests find elements by their accessible labels.
        .with_debug_info(std::env::var("PROFILE").is_ok_and(|p| p == "debug"));
    if let Err(error) = slint_build::compile_with_config("ui/main.slint", config) {
        println!("cargo::error=the Slint UI does not compile: {error}");
    }
}
