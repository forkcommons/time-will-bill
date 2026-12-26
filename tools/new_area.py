#!/usr/bin/env python3
"""Makes the crate of every area in tools/areas.json that has none yet, and registers all of them in the server.
An existing crate is never changed. Run: python tools/new_area.py"""
import json, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
# These are programs of their own, not parts of the server.
NO_CRATE = {"desktop", "phone", "extension"}
keys = sorted(k for k in json.loads((ROOT / "tools/areas.json").read_text(encoding="utf-8")) if k not in NO_CRATE)


def write(path: pathlib.Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


made = 0
for key in keys:
    crate = ROOT / "crates/areas" / key
    if (crate / "Cargo.toml").exists():
        continue
    made += 1
    write(crate / "Cargo.toml", f"""[package]
name = "twb-{key}"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
twb-core.workspace = true
rusqlite.workspace = true
serde.workspace = true
serde_json.workspace = true
ts-rs.workspace = true

[dev-dependencies]
twb-core = {{ workspace = true, features = ["testing"] }}
tokio.workspace = true
""")
    write(crate / "src/lib.rs", f"""//! Area `{key}`. Not built yet: see crates/areas/README.md.

use twb_core::Area;

pub fn area() -> Area {{
    Area::new("{key}")
}}

#[cfg(test)]
mod tests {{
    #[test]
    fn the_area_has_its_name() {{
        assert_eq!(super::area().name, "{key}");
    }}
}}
""")

names = [k.replace("-", "_") for k in keys]
write(ROOT / "crates/server/src/areas.rs", "// Written by tools/new_area.py. Do not edit.\n\nuse twb_core::Area;\n\n#[rustfmt::skip]\npub fn all() -> Vec<Area> {\n    vec![\n"
      + "".join(f"        twb_{n}::area(),\n" for n in names) + "    ]\n}\n")

manifest = ROOT / "crates/server/Cargo.toml"
text = manifest.read_text(encoding="utf-8")
start, end = "# areas: written by tools/new_area.py\n", "# end of areas\n"
head, rest = text.split(start)
_, tail = rest.split(end)
write(manifest, head + start + "".join(f'twb-{k} = {{ path = "../areas/{k}" }}\n' for k in keys) + end + tail)
print(f"{made} crates made, {len(keys)} registered")
