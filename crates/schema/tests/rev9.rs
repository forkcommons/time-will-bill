//! Review 9: the client-session migrations on a database with old sessions and people.

use rusqlite::Connection;
use twb_schema::{MIGRATIONS, migrate_with};

#[test]
fn old_hidden_portal_accounts_go_inactive_and_keep_their_history() {
    let mut c = Connection::open_in_memory().unwrap();
    let before: Vec<twb_schema::Migration> = MIGRATIONS
        .iter()
        .copied()
        .filter(|m| !(m.area == "core" && m.version >= 5))
        .collect();
    migrate_with(&mut c, None, &before).unwrap();

    let now = "2026-03-04T10:00:00Z";
    c.execute(
        "INSERT INTO clients (name, status, portal_enabled, portal_username, portal_password_hash, created_at, updated_at)
         VALUES ('Acme', 'active', 1, 'acme-portal', 'x', ?1, ?1)",
        [now],
    )
    .unwrap();
    let client_id = c.last_insert_rowid();
    c.execute(
        "INSERT INTO users (username, role, created_at, password_hash) VALUES ('office1', 'user', ?1, 'hash1')",
        [now],
    )
    .unwrap();
    let office = c.last_insert_rowid();
    // Old hidden portal users made by the earlier build (one with a suffix).
    c.execute(
        "INSERT INTO users (username, role, created_at, client_id, client_portal_enabled, portal_only)
         VALUES ('portal-client-1', 'client_portal', ?1, ?2, 1, 0)",
        rusqlite::params![now, client_id],
    )
    .unwrap();
    let shadow = c.last_insert_rowid();
    c.execute(
        "INSERT INTO users (username, role, created_at, client_id, client_portal_enabled, portal_only)
         VALUES ('portal-client-1-1', 'client_portal', ?1, ?2, 1, 0)",
        rusqlite::params![now, client_id],
    )
    .unwrap();
    let shadow2 = c.last_insert_rowid();
    // Also an old hidden portal user whose portal switch is off.
    c.execute(
        "INSERT INTO users (username, role, created_at, client_id, client_portal_enabled, portal_only)
         VALUES ('portal-client-2', 'client_portal', ?1, ?2, 0, 0)",
        rusqlite::params![now, client_id],
    )
    .unwrap();
    let shadow_off = c.last_insert_rowid();

    let insert = |token: &str, user: i64, mark: &str| {
        c.execute(
            "INSERT INTO core_sessions (token_hash, user_id, password_mark, created_at, last_seen_at, expires_at, remember)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, 0)",
            rusqlite::params![token, user, mark, now, "2026-03-05T10:00:00Z"],
        )
        .unwrap();
    };
    insert("hash_office", office, "markoffice");
    insert("hash_shadow", shadow, "markempty");
    insert("hash_shadow2", shadow2, "markempty");
    insert("hash_shadow_off", shadow_off, "markempty");
    let people_before: i64 = c
        .query_row("SELECT count(*) FROM users", [], |r| r.get(0))
        .unwrap();

    // Apply the full list: core 0005 and 0006 are pending.
    let report = migrate_with(&mut c, None, MIGRATIONS).unwrap();
    assert_eq!(report.applied, 2, "0005 and 0006 run: {report:?}");

    let sessions: i64 = c
        .query_row("SELECT count(*) FROM core_sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sessions, 3, "the hidden account's office session is gone");
    let people_after: i64 = c
        .query_row("SELECT count(*) FROM users", [], |r| r.get(0))
        .unwrap();
    assert_eq!(people_after, people_before, "no people lost");
    let client_name: String = c
        .query_row("SELECT name FROM clients WHERE id = ?1", [client_id], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(client_name, "Acme");

    let row = |token: &str| -> (Option<i64>, Option<i64>, String) {
        c.query_row(
            "SELECT user_id, client_id, kind FROM core_sessions WHERE token_hash = ?1",
            [token],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    };
    let office_row = row("hash_office");
    assert_eq!(office_row, (Some(office), None, "user".to_owned()));
    let shadow_row = row("hash_shadow");
    assert_eq!(shadow_row, (None, Some(client_id), "client".to_owned()));
    let shadow2_row = row("hash_shadow2");
    assert_eq!(shadow2_row, (None, Some(client_id), "client".to_owned()));
    // No office session is left for a hidden account.
    let off: i64 = c
        .query_row(
            "SELECT count(*) FROM core_sessions WHERE token_hash = 'hash_shadow_off' OR user_id = ?1",
            [shadow_off],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(off, 0);
    let active: i64 = c
        .query_row(
            "SELECT count(*) FROM users WHERE username LIKE 'portal-client-%' AND is_active = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(active, 0, "nobody signs in with a hidden account");
    let office_active: bool = c
        .query_row(
            "SELECT is_active = 1 FROM users WHERE id = ?1",
            [office],
            |r| r.get(0),
        )
        .unwrap();
    assert!(office_active);
    let idx: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name IN
             ('ix_core_sessions_user_id', 'ix_core_sessions_client_id')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(idx, 2);
    let mut fk = c.prepare("PRAGMA foreign_key_check").unwrap();
    let bad = fk.query_map([], |_| Ok(())).unwrap().count();
    assert_eq!(bad, 0, "foreign key check");
    let shadow_still: i64 = c
        .query_row(
            "SELECT count(*) FROM users WHERE username LIKE 'portal-client-%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(shadow_still, 3, "old hidden user rows stay");
}
