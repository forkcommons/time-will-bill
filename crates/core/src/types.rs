//! TypeScript types from Rust. An area writes, in a test or in its `lib.rs`:
//!
//! ```ignore
//! twb_core::export_types!("goals", Goal, GoalInput);
//! ```
//!
//! `cargo test -p twb-goals export_types` writes `web/src/areas/goals/types/*.ts`.

use std::path::PathBuf;

pub fn config(area: &str) -> ts_rs::Config {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/areas")
        .join(area)
        .join("types");
    // ids and counts are numbers in JSON.
    ts_rs::Config::new()
        .with_out_dir(out)
        .with_large_int("number")
}

/// Writes `types/index.ts`, which names every type of the folder.
pub fn write_index(area: &str) -> std::io::Result<()> {
    let dir = config(area).out_dir().to_owned();
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let file = entry?.file_name().to_string_lossy().into_owned();
        if let Some(name) = file.strip_suffix(".ts").filter(|n| *n != "index") {
            names.push(name.to_owned());
        }
    }
    names.sort();
    let mut text = String::from("// Written by `cargo test export_types`. Do not edit.\n");
    for name in names {
        text += &format!("export type {{ {name} }} from \"./{name}.ts\";\n");
    }
    std::fs::write(dir.join("index.ts"), text)
}

/// Removes the types of the last run, so that none stays that the crate no longer has.
pub fn clear(area: &str) -> std::io::Result<()> {
    match std::fs::remove_dir_all(config(area).out_dir()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[macro_export]
macro_rules! export_types {
    ($area:literal, $($ty:ty),+ $(,)?) => {
        #[cfg(test)]
        #[test]
        fn export_types() {
            let config = $crate::types::config($area);
            $crate::types::clear($area).expect("remove the old types");
            $(<$ty as $crate::ts_rs::TS>::export_all(&config).expect("write the types");)+
            $crate::types::write_index($area).expect("write index.ts");
        }
    };
}
