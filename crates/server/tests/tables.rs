use std::process::Command;

/// ARCHITECTURE.md line 24: an area writes only its own tables. A new case is red here.
#[test]
fn no_area_writes_another_areas_tables() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let script = format!("{root}/tools/check_tables.py");
    for python in ["python", "python3"] {
        match Command::new(python).arg(&script).current_dir(root).output() {
            Ok(out) => {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                assert!(
                    out.status.success(),
                    "tools/check_tables.py found a write to another area's table:\n{text}"
                );
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => panic!("could not run {python}: {e}"),
        }
    }
    panic!("python is needed to run tools/check_tables.py");
}

/// The tool's own small tests: escaped/continued strings, joined literals, included and migration
/// SQL, and fixed lists.
#[test]
fn the_check_tables_tool_sees_escapes_joined_literals_sql_files_and_fixed_lists() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let script = format!("{root}/tools/check_tables_test.py");
    for python in ["python", "python3"] {
        match Command::new(python).arg(&script).current_dir(root).output() {
            Ok(out) => {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                assert!(
                    out.status.success(),
                    "tools/check_tables_test.py failed:\n{text}"
                );
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => panic!("could not run {python}: {e}"),
        }
    }
    panic!("python is needed to run tools/check_tables_test.py");
}
