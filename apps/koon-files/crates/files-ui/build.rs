// A build script stops the build by panicking.
#![allow(clippy::expect_used)]

include!("../../../koon-theme/compile_ui.rs");

fn main() {
    compile_ui("ui/main.slint");
}
