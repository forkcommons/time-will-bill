//! Exposes `TWB_BUILD_VERSION` (falling back to `CARGO_PKG_VERSION`) so packaged builds report their build version.
fn main() {
    println!("cargo:rerun-if-env-changed=TWB_BUILD_VERSION");
    let version = match std::env::var("TWB_BUILD_VERSION") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => env!("CARGO_PKG_VERSION").to_owned(),
    };
    println!("cargo:rustc-env=TWB_BUILD_VERSION={version}");
}
