//! Puts every `migrations/<area>/NNNN_*.sql` into the program, so that an area adds a file and nothing else.
use std::{env, fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("migrations");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut found = Vec::new();
    for area in fs::read_dir(&root).unwrap() {
        let area = area.unwrap().path();
        if !area.is_dir() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", area.display());
        for file in fs::read_dir(&area).unwrap() {
            let file = file.unwrap().path();
            let name = file.file_name().unwrap().to_str().unwrap().to_owned();
            if !name.ends_with(".sql") {
                continue;
            }
            let version: u32 = name
                .split_once('_')
                .and_then(|(n, _)| n.parse().ok())
                .unwrap_or_else(|| panic!("{}: the name must be NNNN_words.sql", file.display()));
            let area_name = area.file_name().unwrap().to_str().unwrap().to_owned();
            found.push((version, area_name, name, file.clone()));
        }
    }
    found.sort();
    for pair in found.windows(2) {
        assert!(
            (pair[0].0, &pair[0].1) != (pair[1].0, &pair[1].1),
            "two migrations with the same number in area {}",
            pair[0].1
        );
    }
    let mut out = String::from("pub static MIGRATIONS: &[Migration] = &[\n");
    for (version, area, name, path) in found {
        out += &format!(
            "    Migration {{ area: {area:?}, version: {version}, name: {name:?}, sql: include_str!({:?}) }},\n",
            path.display().to_string()
        );
    }
    out += "];\n";
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("migrations.rs"),
        out,
    )
    .unwrap();
}
