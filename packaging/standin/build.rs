fn main() {
    println!("cargo:rerun-if-env-changed=TWB_BUILD_VERSION");
    let version = match std::env::var("TWB_BUILD_VERSION") {
        Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => env!("CARGO_PKG_VERSION").to_string(),
    };
    println!("cargo:rustc-env=TWB_BUILD_VERSION={version}");
}
