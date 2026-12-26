//! Lets the tests find controls by their names: `slint!` keeps those only with
//! this variable. The library itself has no `slint!`.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-env=SLINT_EMIT_DEBUG_INFO=1");
}
