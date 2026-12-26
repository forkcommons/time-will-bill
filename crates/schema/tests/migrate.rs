use rusqlite::Connection;
use twb_schema::{Error, MIGRATIONS, Migration, migrate, migrate_with};

fn open(path: &std::path::Path) -> Connection {
    let c = Connection::open(path).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    c
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("twb-schema-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const ONE: Migration = Migration {
    area: "a",
    version: 1,
    name: "0001_a.sql",
    sql: "CREATE TABLE one (id INTEGER PRIMARY KEY, two_id INTEGER REFERENCES two(id)); ",
};
const TWO: Migration = Migration {
    area: "b",
    version: 1,
    name: "0001_b.sql",
    sql: "CREATE TABLE two (id INTEGER PRIMARY KEY, one_id INTEGER REFERENCES one(id));",
};

#[test]
fn all_migrations_apply_and_a_second_run_does_nothing() {
    let mut c = Connection::open_in_memory().unwrap();
    assert_eq!(migrate(&mut c, None).unwrap().applied, MIGRATIONS.len());
    assert_eq!(migrate(&mut c, None).unwrap().applied, 0);
    let fk: i64 = c
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk, 1);
    assert!(
        twb_schema::tables(&c)
            .unwrap()
            .iter()
            .any(|(t, cols)| t == "weekly_time_goals" && cols.contains(&"target_hours".to_owned()))
    );
}

#[test]
fn an_upgrade_of_an_existing_database_makes_a_copy_first() {
    let dir = scratch("copy");
    let file = dir.join("t.db");
    let mut c = open(&file);
    let first = migrate_with(&mut c, Some(&file), &[ONE, TWO]).unwrap();
    assert_eq!((first.applied, first.safety_copy), (2, None));
    c.execute("INSERT INTO one (id) VALUES (7)", []).unwrap();
    let three = Migration {
        area: "a",
        version: 2,
        name: "0002_a.sql",
        sql: "ALTER TABLE one ADD COLUMN x TEXT;",
    };
    let report = migrate_with(&mut c, Some(&file), &[ONE, TWO, three]).unwrap();
    let copy = Connection::open(report.safety_copy.unwrap()).unwrap();
    let id: i64 = copy
        .query_row("SELECT id FROM one", [], |r| r.get(0))
        .unwrap();
    assert_eq!(id, 7);
    assert!(copy.prepare("SELECT x FROM one").is_err());
    drop((copy, c));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_newer_database_is_refused() {
    let mut c = Connection::open_in_memory().unwrap();
    migrate_with(&mut c, None, &[ONE, TWO]).unwrap();
    assert!(matches!(
        migrate_with(&mut c, None, &[ONE]),
        Err(Error::Newer { .. })
    ));
}

#[test]
fn a_failed_migration_leaves_nothing_behind() {
    let mut c = Connection::open_in_memory().unwrap();
    let bad = Migration {
        area: "c",
        version: 1,
        name: "0001_c.sql",
        sql: "CREATE TABLE three (id INTEGER); CREATE TABLE broken (",
    };
    assert!(migrate_with(&mut c, None, &[ONE, TWO, bad]).is_err());
    assert!(twb_schema::tables(&c).unwrap().is_empty());
}

#[test]
fn rows_that_point_to_nothing_stop_the_upgrade() {
    let mut c = Connection::open_in_memory().unwrap();
    let bad = Migration {
        area: "c",
        version: 1,
        name: "0001_c.sql",
        sql: "INSERT INTO one (id, two_id) VALUES (1, 99);",
    };
    assert!(matches!(
        migrate_with(&mut c, None, &[ONE, TWO, bad]),
        Err(Error::ForeignKeys(_))
    ));
    assert!(twb_schema::tables(&c).unwrap().is_empty());
}

#[test]
fn a_lower_number_that_arrives_later_is_still_applied() {
    let mut c = Connection::open_in_memory().unwrap();
    let late = Migration {
        area: "b",
        version: 2,
        name: "0002_b.sql",
        sql: "ALTER TABLE two ADD COLUMN y TEXT;",
    };
    let higher = Migration {
        area: "a",
        version: 3,
        name: "0003_a.sql",
        sql: "ALTER TABLE one ADD COLUMN z TEXT;",
    };
    migrate_with(&mut c, None, &[ONE, TWO, higher]).unwrap();
    assert_eq!(
        migrate_with(&mut c, None, &[ONE, TWO, late, higher])
            .unwrap()
            .applied,
        1
    );
    assert!(c.prepare("SELECT y FROM two").is_ok());
}
