//! Reserve a generous main-thread stack. Debug builds of a GPU UI keep large
//! frame trees on the stack, and the default 1 MiB Windows stack overflows
//! before the first frame is committed.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target != "windows" {
        return;
    }
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if env == "msvc" {
        println!("cargo:rustc-link-arg=/STACK:16777216");
    } else {
        println!("cargo:rustc-link-arg=-Wl,--stack,16777216");
    }
}
