#!/usr/bin/env python3
"""Checks that an area writes only its own tables (ARCHITECTURE.md, line 24).

  python tools/check_tables.py [--list-allow]

A table belongs to the area whose migration created it (`crates/schema/migrations/<area>/`).
The tool reads all Rust code (not tests) and finds INSERT, UPDATE, DELETE and REPLACE on a
table of another area. Each case prints `file:line: table (owner: <area>)`.
Exit 1 when there is a case that is not in the allow list.
"""
import argparse, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
MIGRATIONS = ROOT / "crates" / "schema" / "migrations"

# Cases that have to stay: (path, table, how many writes, reason). No line numbers, so an edit
# above a write does not break the check; one write more than the number is a new case.
ALLOW = [
    ('crates/areas/apikeys/src/push.rs', 'push_subscriptions', 7, 'push_subscriptions is declared in the phone migration; there is no phone crate (apikeys keeps the old phone doors)'),
    ('crates/areas/backup/src/store.rs', 'users', 2, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'user_recovery_codes', 2, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'settings', 1, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'core_settings', 1, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'webhooks', 1, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'calendar_integrations', 1, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'invoice_links', 1, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/backup/src/store.rs', 'api_tokens', 1, 'backup restore rewrites every table from the backup file'),
    ('crates/areas/bills/src/status.rs', '{table}', 1, 'the tables come from a fixed list in this function, all owned by bills (invoice_items, invoice_emails, invoice_approvals, invoice_images)'),
    ('crates/areas/monitoring/src/lib.rs', '{table}', 1, 'the tables come from a fixed list in this function, all owned by monitoring'),
    ('crates/areas/prices/src/costs.rs', 'time_entries', 1, 'ARCHITECTURE.md line 24: prices alone writes billable_rate, cost_rate and billable of time_entries in the same transaction as the price change'),
    ('crates/areas/prices/src/prepaid.rs', 'time_entries', 1, 'ARCHITECTURE.md line 24: prices alone writes billable_rate, cost_rate and billable of time_entries in the same transaction as the price change'),
    ('crates/areas/prices/src/snapshot.rs', 'time_entries', 3, 'ARCHITECTURE.md line 24: prices alone writes billable_rate, cost_rate and billable of time_entries in the same transaction as the price change'),
    ('crates/areas/prices/src/lines.rs', '{}', 4, 'the table comes from List::table(), a closed enum of prices tables (rate_overrides, person_rates, client_rates)'),
    ('crates/core/src/auth.rs', 'users', 2, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/auth.rs', 'api_tokens', 2, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/db.rs', 'audit_logs', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/db.rs', 'activities', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/doors.rs', 'users', 4, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/doors.rs', 'user_roles', 2, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/seed.rs', 'permissions', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/seed.rs', 'roles', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/seed.rs', 'role_permissions', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/seed.rs', 'settings', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/settings.rs', 'settings', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/settings.rs', 'users', 1, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/core/src/push.rs', 'push_subscriptions', 2, 'core::push is the one shared browser-push sender; push_subscriptions is declared in the phone migration (there is no phone crate)'),
    ('crates/core/src/web.rs', 'api_tokens', 2, 'core is the base layer, not an area; it holds sign-in, sessions, seeding, settings and the audit log before the areas'),
    ('crates/areas/backup/src/store.rs', 'integrations', 2, 'a restore without secret.key clears the sealed secrets it cannot read'),
    ('crates/areas/backup/src/store.rs', 'integration_credentials', 1, 'a restore without secret.key clears the sealed secrets it cannot read'),
    ('crates/areas/backup/src/store.rs', 'payment_gateways', 1, 'a restore without secret.key clears the sealed secrets it cannot read'),
]


def table_owners():
    """{table: area} from CREATE TABLE in the migrations."""
    owners = {}
    create = re.compile(
        r"""CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?["`\[]?([A-Za-z_][A-Za-z0-9_]*)["`\]]?""",
        re.I,
    )
    for area_dir in sorted(p for p in MIGRATIONS.iterdir() if p.is_dir()):
        for sql in sorted(area_dir.glob("*.sql")):
            text = sql.read_text(encoding="utf-8")
            text = re.sub(r"--[^\n]*", "", text)
            text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
            for m in create.finditer(text):
                owners.setdefault(m.group(1).lower(), area_dir.name)
    return owners


def rust_strings(text):
    """Yields (start_offset, content) for every Rust string literal (not comments)."""
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif c == "r" and i + 1 < n and (text[i + 1] == '"' or text[i + 1] == "#"):
            # raw string r"..." or r#"..."#
            j = i + 1
            hashes = 0
            while j < n and text[j] == "#":
                hashes += 1
                j += 1
            if j < n and text[j] == '"':
                end = '"' + "#" * hashes
                k = text.find(end, j + 1)
                if k < 0:
                    break
                yield i + 1, text[j + 1:k]
                i = k + len(end)
            else:
                i += 1
        elif c == "'":
            # character literal ('x', '\n') or lifetime; skip it so a quote in it is not a string
            if i + 2 < n and text[i + 2] == "'":
                i += 3
            elif i + 3 < n and text[i + 1] == "\\" and text[i + 3] == "'":
                i += 4
            else:
                i += 1
        elif c == '"':
            j, buf = i + 1, []
            while j < n:
                if text[j] == "\\" and j + 1 < n:
                    buf.append(text[j:j + 2])
                    j += 2
                elif text[j] == '"':
                    break
                else:
                    buf.append(text[j])
                    j += 1
            yield i, "".join(buf)
            i = j + 1
        else:
            i += 1


def line_of(text, offset):
    return text.count("\n", 0, offset) + 1


WRITE = re.compile(
    r"""(?ix)
    \b(?:
        (?:INSERT|REPLACE)\s+(?:OR\s+[A-Z]+\s+)?INTO\s+(?P<ins>[^\s(;]+)
      | DELETE\s+FROM\s+(?P<del>[^\s(;]+)
      | UPDATE\s+(?:OR\s+[A-Z]+\s+)?(?P<upd>[^\s(;]+)\s+SET\b
    )
    """
)


def clean_table(token):
    return token.strip().strip('"`[]').rstrip(",;").lower()


def file_area(rel):
    parts = rel.parts
    if len(parts) >= 3 and parts[0] == "crates" and parts[1] == "areas":
        return parts[2]
    if len(parts) >= 2 and parts[0] == "crates":
        return parts[1]
    return parts[0] if parts else ""


def is_test_path(rel):
    parts = rel.parts
    if any(p in ("tests", "benches", "examples") for p in parts):
        return True
    if rel.name in ("testing.rs",):
        return True
    return False


def without_cfg_test(text):
    """Blank out `#[cfg(test)] ...` items, keeping offsets and line numbers."""
    out = list(text)
    pattern = re.compile(r"#\[\s*cfg\(test\)\s*\]")
    for m in pattern.finditer(text):
        j = m.end()
        depth, started = 0, False
        while j < len(text):
            c = text[j]
            if c == '"':
                j += 1
                while j < len(text) and text[j] != '"':
                    j += 2 if text[j] == "\\" else 1
            elif c == "'" and j + 1 < len(text) and text[j + 1] != "{":
                # character literal ('x' or '\n'); a lifetime has no closing quote
                if j + 2 < len(text) and text[j + 2] == "'":
                    j += 2
                elif j + 3 < len(text) and text[j + 1] == "\\" and text[j + 3] == "'":
                    j += 3
            elif c == "{":
                depth += 1
                started = True
            elif c == "}":
                depth -= 1
                if started and depth == 0:
                    break
            elif not started and c == ";" and depth == 0:
                break
            j += 1
        end = min(j + 1, len(text))
        for k in range(m.start(), end):
            if out[k] != "\n":
                out[k] = " "
    return "".join(out)


def cases():
    owners = table_owners()
    for path in sorted(ROOT.glob("crates/**/*.rs")):
        rel = path.relative_to(ROOT)
        if "target" in rel.parts or is_test_path(rel):
            continue
        text = path.read_text(encoding="utf-8")
        masked = without_cfg_test(text)
        area = file_area(rel)
        for start, content in rust_strings(masked):
            for m in WRITE.finditer(content):
                token = m.group("ins") or m.group("del") or m.group("upd")
                table = clean_table(token)
                if not re.fullmatch(r"[a-z_][a-z0-9_]*", table):
                    # Dynamic table name (format!): report it separately.
                    line = line_of(text, start + m.start())
                    yield rel.as_posix(), line, table, "?", "dynamic"
                    continue
                owner = owners.get(table)
                if owner and owner != area:
                    line = line_of(text, start + m.start())
                    yield rel.as_posix(), line, table, owner, ""


def allowed(rel, line, table, used):
    for i, (p, t, count, _why) in enumerate(ALLOW):
        if rel == p and table == t and used.get(i, 0) < count:
            used[i] = used.get(i, 0) + 1
            return True
    return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--list-allow", action="store_true")
    args = parser.parse_args()
    if args.list_allow:
        for p, t, count, why in ALLOW:
            print(f"{p}: {t} x{count}: {why}")
        return 0
    found = list(cases())
    used = set()
    bad = 0
    for rel, line, table, owner, kind in found:
        if allowed(rel, line, table, used):
            continue
        if kind == "dynamic":
            print(f"{rel}:{line}: table {table} (dynamic table name)")
        else:
            print(f"{rel}:{line}: table {table} (owner: {owner})")
        bad += 1
    for i, (p, t, count, why) in enumerate(ALLOW):
        if used.get(i, 0) < count:
            print(f"allow entry allows more writes than there are: {p}: {t} x{count} ({why})")
            bad += 1
    if bad:
        print(f"{bad} case(s) outside the allow list.")
        return 1
    print("no case outside the allow list.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
