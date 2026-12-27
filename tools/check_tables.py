#!/usr/bin/env python3
r"""Checks that an area writes only its own tables (ARCHITECTURE.md, line 24).

  python tools/check_tables.py [--list-allow]

A table belongs to the area whose migration created it (`crates/schema/migrations/<area>/`).
The tool reads all Rust code (not tests), the `.sql` files that Rust code includes, the non-test
`.sql` files of the areas and every migration SQL file. It finds INSERT, UPDATE, DELETE, REPLACE,
ALTER TABLE, DROP TABLE and CREATE INDEX/TRIGGER/TABLE on a table of another area. Each case
prints `file:line: table (owner: <area>)`. Rust escapes and `\` line continuations are decoded,
`concat!` and `format!` are joined (a table name that cannot be read is reported as dynamic), and
a table name taken from a fixed list (a `for .. in [..]` list or a function returning a fixed
list) is checked once per table in the list.
Exit 1 when there is a case that is not in the allow list.
"""
import argparse, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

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
    ('crates/areas/prices/src/costs.rs', 'time_entries', 1, 'ARCHITECTURE.md line 24: prices alone writes billable_rate, cost_rate and billable of time_entries in the same transaction as the price change'),
    ('crates/areas/prices/src/prepaid.rs', 'time_entries', 1, 'ARCHITECTURE.md line 24: prices alone writes billable_rate, cost_rate and billable of time_entries in the same transaction as the price change'),
    ('crates/areas/prices/src/snapshot.rs', 'time_entries', 3, 'ARCHITECTURE.md line 24: prices alone writes billable_rate, cost_rate and billable of time_entries in the same transaction as the price change'),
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
    ('crates/schema/migrations/core/0006_hidden_portal_accounts_off.sql', 'users', 1, 'migration 0006 hides the old portal people; it is already applied and core is the base layer'),
    ('crates/schema/migrations/time/0002_task_billable_and_idempotency.sql', 'tasks', 1, 'migration 0002 adds the billable column to tasks; it was written before the area split and is already applied'),
]

WRITE = re.compile(
    r"""(?ix)
    \b(?:
        (?:INSERT|REPLACE)\s+(?:OR\s+[A-Z]+\s+)?INTO\s+(?P<ins>[^\s(;]+)
      | DELETE\s+FROM\s+(?P<del>[^\s(;]+)
      | UPDATE\s+(?:OR\s+[A-Z]+\s+)?(?P<upd>[^\s(;]+)\s+SET\b
      | ALTER\s+TABLE\s+(?P<alter>[^\s(;]+)
      | DROP\s+TABLE\s+(?:IF\s+EXISTS\s+)?(?P<drop>[^\s(;]+)
      | CREATE\s+(?:UNIQUE\s+)?INDEX\s+(?:IF\s+NOT\s+EXISTS\s+)?\S+\s+ON\s+(?P<idx>[^\s(;]+)
      | CREATE\s+(?:TEMP|TEMPORARY\s+)?TRIGGER\s+(?:IF\s+NOT\s+EXISTS\s+)?\S+\s+ON\s+(?P<trg>[^\s(;]+)
      | CREATE\s+(?:TEMP|TEMPORARY\s+)?TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?(?P<ctab>[^\s(;]+)
    )
    """
)

TABLE_RE = re.compile(r"[a-z_][a-z0-9_]*")
MARK = "{?}"


def migrations_dir(root=ROOT):
    return root / "crates" / "schema" / "migrations"


def strip_sql_comments(text):
    """Blanks SQL comments, keeping offsets and line breaks."""
    out = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("--", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            end = n if j < 0 else j + 2
            out.append("".join("\n" if c == "\n" else " " for c in text[i:end]))
            i = end
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


def table_owners(root=ROOT):
    """{table: area} from CREATE TABLE in the migrations."""
    owners = {}
    create = re.compile(
        r"""CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?["`\[]?([A-Za-z_][A-Za-z0-9_]*)["`\]]?""",
        re.I,
    )
    mig = migrations_dir(root)
    if not mig.exists():
        return owners
    for area_dir in sorted(p for p in mig.iterdir() if p.is_dir()):
        for sql in sorted(area_dir.glob("*.sql")):
            text = strip_sql_comments(sql.read_text(encoding="utf-8"))
            for m in create.finditer(text):
                owners.setdefault(m.group(1).lower(), area_dir.name)
    return owners


# ---------------------------------------------------------------------------
# A small Rust reader: comments, strings, escapes, macros, blocks
# ---------------------------------------------------------------------------

def decode_rust_string(raw):
    """Decode the inside of a normal Rust string literal."""
    out = []
    i, n = 0, len(raw)
    while i < n:
        c = raw[i]
        if c != "\\" or i + 1 >= n:
            out.append(c)
            i += 1
            continue
        e = raw[i + 1]
        simple = {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "\\": "\\", '"': '"', "'": "'"}
        if e in simple:
            out.append(simple[e])
            i += 2
        elif e == "\n":
            # A line continuation: skip the newline and the whitespace on the next line.
            i += 2
            while i < n and raw[i] in " \t\r\n":
                i += 1
        elif e == "\r" and i + 2 < n and raw[i + 2] == "\n":
            i += 3
            while i < n and raw[i] in " \t\r\n":
                i += 1
        elif e == "x" and i + 3 < n:
            try:
                out.append(chr(int(raw[i + 2:i + 4], 16)))
                i += 4
            except ValueError:
                out.append(raw[i:i + 2])
                i += 2
        elif e == "u" and i + 2 < n and raw[i + 2] == "{":
            close = raw.find("}", i + 3)
            if close < 0:
                out.append(raw[i:i + 2])
                i += 2
            else:
                try:
                    out.append(chr(int(raw[i + 3:close], 16)))
                except ValueError:
                    pass
                i = close + 1
        else:
            out.append(e)
            i += 2
    return "".join(out)


def parse_normal_string(text, i):
    """text[i] is `"`; returns (decoded content, offset after the closing quote)."""
    j = i + 1
    n = len(text)
    buf = []
    while j < n:
        if text[j] == "\\" and j + 1 < n:
            buf.append(text[j])
            buf.append(text[j + 1])
            j += 2
        elif text[j] == '"':
            return decode_rust_string("".join(buf)), j + 1
        else:
            buf.append(text[j])
            j += 1
    return decode_rust_string("".join(buf)), n


def try_parse_raw_string(text, i):
    """text[i] is `r`: r"..." or r#"..."#. Returns (content, end) or None."""
    if i >= len(text) or text[i] != "r":
        return None
    j = i + 1
    hashes = 0
    while j < len(text) and text[j] == "#":
        hashes += 1
        j += 1
    if j >= len(text) or text[j] != '"':
        return None
    end_marker = '"' + "#" * hashes
    k = text.find(end_marker, j + 1)
    if k < 0:
        return None
    return text[j + 1:k], k + len(end_marker)


def skip_char_or_lifetime(text, i):
    """text[i] is `'`: skip a character literal, else step over a lifetime tick."""
    n = len(text)
    if i + 2 < n and text[i + 1] != "\\" and text[i + 2] == "'":
        return i + 3
    if i + 1 < n and text[i + 1] == "\\":
        close = text.find("'", i + 2)
        if close >= 0:
            return close + 1
    return i + 1


def skip_comment(text, i):
    """i is at `//` or `/*`; returns the offset after the comment."""
    n = len(text)
    if text.startswith("//", i):
        j = text.find("\n", i)
        return n if j < 0 else j
    depth, i = 1, i + 2
    while i < n and depth:
        if text.startswith("/*", i):
            depth += 1
            i += 2
        elif text.startswith("*/", i):
            depth -= 1
            i += 2
        else:
            i += 1
    return i


def skip_literal(text, i):
    """If a string/char/raw-string starts at i, return the offset after it, else None."""
    c = text[i]
    if c == '"':
        return parse_normal_string(text, i)[1]
    if c == "'":
        return skip_char_or_lifetime(text, i)
    if c == "r":
        raw = try_parse_raw_string(text, i)
        if raw:
            return raw[1]
    return None


def read_ident(text, i):
    j = i
    n = len(text)
    while j < n and (text[j].isalnum() or text[j] == "_"):
        j += 1
    return text[i:j], j


def find_paren_body(text, open_pos):
    """open_pos is at `(`; returns (body_start, body_end, after_close)."""
    depth = 1
    i = open_pos + 1
    n = len(text)
    body_start = i
    while i < n:
        if text.startswith("//", i) or text.startswith("/*", i):
            i = skip_comment(text, i)
            continue
        skipped = skip_literal(text, i)
        if skipped is not None:
            i = skipped
            continue
        if text[i] == "(":
            depth += 1
        elif text[i] == ")":
            depth -= 1
            if depth == 0:
                return body_start, i, i + 1
        i += 1
    return body_start, n, n


def split_args(text, start, end):
    """Split macro arguments at top-level commas. Returns [(trimmed text, offset)]."""
    args = []
    i = start
    piece_start = start
    depths = {"(": 0, "[": 0, "{": 0}
    closing = {")": "(", "]": "[", "}": "{"}
    while i < end:
        if text.startswith("//", i) or text.startswith("/*", i):
            i = skip_comment(text, i)
            continue
        skipped = skip_literal(text, i)
        if skipped is not None:
            i = min(skipped, end)
            continue
        c = text[i]
        if c in depths:
            depths[c] += 1
        elif c in closing:
            k = closing[c]
            if depths[k] > 0:
                depths[k] -= 1
        elif c == "," and all(v == 0 for v in depths.values()):
            args.append((text[piece_start:i], piece_start))
            piece_start = i + 1
        i += 1
    args.append((text[piece_start:end], piece_start))
    result = []
    for raw, off in args:
        trimmed = raw.strip()
        if not trimmed:
            continue
        lead = len(raw) - len(raw.lstrip())
        result.append((trimmed, off + lead))
    return result


def matching_bracket(text, open_pos, opener, closer):
    """Offset of the closing bracket for open_pos, skipping literals/comments; None if none."""
    depth = 1
    i = open_pos + 1
    n = len(text)
    while i < n:
        if text.startswith("//", i) or text.startswith("/*", i):
            i = skip_comment(text, i)
            continue
        skipped = skip_literal(text, i)
        if skipped is not None:
            i = skipped
            continue
        if text[i] == opener:
            depth += 1
        elif text[i] == closer:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return None


def matching_brace_end(text, open_pos):
    """Offset just after the `}` matching open_pos (a `{`); None if not closed."""
    close = matching_bracket(text, open_pos, "{", "}")
    return None if close is None else close + 1


def parse_format(fmt):
    """Split a decoded format string into literal strings and ('ph', key) placeholders."""
    parts = []
    buf = []
    i, n = 0, len(fmt)
    while i < n:
        c = fmt[i]
        if c == "{":
            if i + 1 < n and fmt[i + 1] == "{":
                buf.append("{")
                i += 2
                continue
            j = i + 1
            while j < n and fmt[j] != "}":
                j += 1
            if j >= n:
                buf.append(c)
                i += 1
                continue
            inside = fmt[i + 1:j]
            key = inside.split(":", 1)[0]
            if buf:
                parts.append("".join(buf))
                buf = []
            parts.append(("ph", key))
            i = j + 1
        elif c == "}" and i + 1 < n and fmt[i + 1] == "}":
            buf.append("}")
            i += 2
        else:
            buf.append(c)
            i += 1
    if buf:
        parts.append("".join(buf))
    return parts


class RustContext:
    def __init__(self, text, path, root):
        self.text = text
        self.path = path
        self.root = root

    def crate_dir(self):
        d = self.path.parent
        while d != d.parent:
            if (d / "Cargo.toml").exists():
                return d
            d = d.parent
        return self.path.parent


def all_string_literals(text):
    """Every string literal in a piece of Rust code, decoded (not comments)."""
    values = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i) or text.startswith("/*", i):
            i = skip_comment(text, i)
            continue
        if text[i] == "r":
            raw = try_parse_raw_string(text, i)
            if raw:
                values.append(raw[0])
                i = raw[1]
                continue
        if text[i] == '"':
            value, end = parse_normal_string(text, i)
            values.append(value)
            i = end
            continue
        if text[i] == "'":
            i = skip_char_or_lifetime(text, i)
            continue
        i += 1
    return values


def function_literals(name, ctx):
    """String literals in the body of `fn <name>(...)` in the same file, or None."""
    pattern = re.compile(r"\bfn\s+" + re.escape(name) + r"\s*\(")
    m = pattern.search(ctx.text)
    if not m:
        return None
    # Skip the parameter list, then find the opening brace of the body.
    open_paren = ctx.text.find("(", m.start())
    close_paren = matching_bracket(ctx.text, open_paren, "(", ")")
    if close_paren is None:
        return None
    i = close_paren + 1
    while i < len(ctx.text) and ctx.text[i] != "{":
        i += 1
    if i >= len(ctx.text):
        return None
    end = matching_brace_end(ctx.text, i)
    if end is None:
        return None
    return all_string_literals(ctx.text[i + 1:end - 1]) or None


def for_list_values(ident, offset, ctx):
    """Values of `for <ident> in [ "a", "b" ]` whose body contains offset; None if none."""
    pattern = re.compile(r"\bfor\s+" + re.escape(ident) + r"\s+in\s*\[")
    result = None
    for m in pattern.finditer(ctx.text, 0, offset):
        open_bracket = ctx.text.find("[", m.start())
        close_bracket = matching_bracket(ctx.text, open_bracket, "[", "]")
        if close_bracket is None:
            continue
        k = close_bracket + 1
        while k < len(ctx.text) and ctx.text[k].isspace():
            k += 1
        if k >= len(ctx.text) or ctx.text[k] != "{":
            continue
        end = matching_brace_end(ctx.text, k)
        if end is None or not (k < offset < end):
            continue
        values = []
        for arg, arg_off in split_args(ctx.text, open_bracket + 1, close_bracket):
            values.extend(resolve_expr(arg, arg_off, ctx))
        result = values or [MARK]
    return result


def resolve_expr(expr, offset, ctx):
    """The possible string values of a Rust expression, or [MARK] if it cannot be read."""
    expr = expr.strip()
    if not expr:
        return [MARK]
    if expr[0] == '"':
        value, end = parse_normal_string(expr, 0)
        return [value] if end == len(expr) else [MARK]
    if expr.startswith("r"):
        raw = try_parse_raw_string(expr, 0)
        if raw and raw[1] == len(expr):
            return [raw[0]]

    # A macro call that makes or supplies a string.
    macro = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s*!\s*\(", expr)
    if macro:
        open_paren = expr.find("(", macro.start())
        body_start, body_end, after = find_paren_body(expr, open_paren)
        if after == len(expr):
            args = split_args(expr, body_start, body_end)
            name = macro.group(1)
            if name in ("concat", "format"):
                return eval_macro(name, args, offset, ctx)
            if name == "env" and len(args) == 1:
                env_arg = args[0][0].strip()
                if env_arg == '"CARGO_MANIFEST_DIR"':
                    return [str(ctx.crate_dir())]
            return [MARK]

    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", expr):
        values = for_list_values(expr, offset, ctx)
        return values if values else [MARK]

    # A call whose function returns a fixed list (`list.table()` and the like).
    call = re.search(r"([A-Za-z_][A-Za-z0-9_]*)\s*\([^()]*\)\s*$", expr)
    if call and expr.endswith(")"):
        literals = function_literals(call.group(1), ctx)
        if literals:
            return literals
    return [MARK]


def eval_macro(name, args, offset, ctx):
    if name == "concat":
        if not args:
            return [""]
        values = [resolve_expr(arg, arg_off, ctx) for arg, arg_off in args]
        results = [""]
        for options in values:
            results = [r + o for r in results for o in options]
            if len(results) > 256:
                results = results[:256]
        return results

    # format!(format_string, args...)
    if not args:
        return [MARK]
    formats = resolve_expr(args[0][0], args[0][1], ctx)
    fmt = formats[0]
    if fmt == MARK:
        return [MARK]
    positional = []
    named = {}
    for arg, arg_off in args[1:]:
        named_match = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.+)$", arg, re.S)
        if named_match:
            named[named_match.group(1)] = (
                named_match.group(2).strip(),
                arg_off + named_match.start(2),
            )
        else:
            positional.append((arg, arg_off))
    results = [""]
    auto = 0
    for part in parse_format(fmt):
        if isinstance(part, str):
            results = [r + part for r in results]
            continue
        _, key = part
        if key == "":
            expr = positional[auto] if auto < len(positional) else None
            auto += 1
        elif key.isdigit():
            idx = int(key)
            expr = positional[idx] if idx < len(positional) else None
        elif key in named:
            expr = named[key]
        else:
            expr = (key, offset)
        if expr is None:
            options = [MARK]
        else:
            options = resolve_expr(expr[0], expr[1], ctx)
        results = [r + o for r in results for o in options]
        if len(results) > 256:
            results = results[:256]
    return results


def eval_include_str(args, offset, ctx, including_area, root, includes):
    if not args:
        return
    for arg, arg_off in args:
        for value in resolve_expr(arg, arg_off, ctx):
            if value == MARK:
                continue
            candidates = []
            p = pathlib.Path(value)
            if p.is_absolute():
                candidates.append(p)
            else:
                candidates.append(ctx.path.parent / p)
                candidates.append(ctx.crate_dir() / p)
                candidates.append(root / p)
            for candidate in candidates:
                if candidate.is_file() and candidate.suffix.lower() == ".sql":
                    try:
                        rel = candidate.resolve().relative_to(root.resolve())
                    except ValueError:
                        rel = candidate
                    includes.append((candidate, rel.as_posix(), including_area))
                    break


def rust_units(text, path, root):
    """Yields (offset, [possible SQL strings]) and returns (units, include_str files)."""
    units = []
    includes = []
    i, n = 0, len(text)
    ctx = RustContext(text, path, root)
    while i < n:
        if text.startswith("//", i) or text.startswith("/*", i):
            i = skip_comment(text, i)
            continue
        if text[i] == "r":
            raw = try_parse_raw_string(text, i)
            if raw:
                units.append((i, [raw[0]]))
                i = raw[1]
                continue
        c = text[i]
        if c == '"':
            value, end = parse_normal_string(text, i)
            units.append((i, [value]))
            i = end
            continue
        if c == "'":
            i = skip_char_or_lifetime(text, i)
            continue
        if c.isalpha() or c == "_":
            ident, j = read_ident(text, i)
            k = j
            while k < n and text[k] in " \t\r\n":
                k += 1
            if k < n and text[k] == "!":
                m = k + 1
                while m < n and text[m] in " \t\r\n":
                    m += 1
                if m < n and text[m] == "(":
                    body_start, body_end, after = find_paren_body(text, m)
                    args = split_args(text, body_start, body_end)
                    if ident == "include_str":
                        rel_area = file_area(pathlib.Path(path).resolve().relative_to(root.resolve()) if root.resolve() in path.resolve().parents else pathlib.Path(path))
                        eval_include_str(args, i, ctx, rel_area, root, includes)
                        i = after
                        continue
                    if ident in ("concat", "format"):
                        units.append((i, eval_macro(ident, args, i, ctx)))
                        i = after
                        continue
            i = j
            continue
        i += 1
    return units, includes


# ---------------------------------------------------------------------------
# Files, areas, cases
# ---------------------------------------------------------------------------

def clean_table(token):
    return token.strip().strip('"`[]').rstrip(",;").lower()


def file_area(rel):
    parts = rel.parts
    if len(parts) >= 3 and parts[0] == "crates" and parts[1] == "areas":
        return parts[2]
    if len(parts) >= 2 and parts[0] == "crates":
        return parts[1]
    return parts[0] if parts else ""


def sql_file_area(rel, including_area):
    parts = rel.parts
    if len(parts) >= 3 and parts[0] == "crates" and parts[1] == "areas":
        return parts[2]
    return including_area or file_area(rel)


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


def line_of(text, offset):
    return text.count("\n", 0, offset) + 1


def sql_cases(sql, base_text, start_offset, rel, area, owners):
    """Yields cases for one SQL text at a Rust start offset (line is in base_text)."""
    for m in WRITE.finditer(sql):
        token = m.group("ins") or m.group("del") or m.group("upd") or m.group("alter") \
            or m.group("drop") or m.group("idx") or m.group("trg") or m.group("ctab")
        table = clean_table(token)
        line = line_of(base_text, start_offset)
        if not TABLE_RE.fullmatch(table):
            yield rel, line, table, "?", "dynamic"
            continue
        owner = owners.get(table)
        if owner and owner != area:
            yield rel, line, table, owner, ""


def cases(root=ROOT):
    root = pathlib.Path(root)
    owners = table_owners(root)
    seen_sql = set()

    # Rust code (not tests) and the .sql files it includes.
    for path in sorted(root.glob("crates/**/*.rs")):
        rel = path.relative_to(root)
        if "target" in rel.parts or is_test_path(rel):
            continue
        text = path.read_text(encoding="utf-8")
        masked = without_cfg_test(text)
        area = file_area(rel)
        units, includes = rust_units(masked, path, root)
        for start, values in units:
            for content in values:
                for case in sql_cases(content, text, start, rel.as_posix(), area, owners):
                    yield case
        for sql_path, sql_rel, including_area in includes:
            key = (sql_rel, sql_file_area(pathlib.Path(sql_rel), including_area))
            if key in seen_sql or not sql_path.is_file():
                continue
            seen_sql.add(key)
            sql_text = sql_path.read_text(encoding="utf-8")
            cleaned = strip_sql_comments(sql_text)
            sql_area = sql_file_area(pathlib.Path(sql_rel), including_area)
            for m in WRITE.finditer(cleaned):
                token = m.group("ins") or m.group("del") or m.group("upd") or m.group("alter") \
                    or m.group("drop") or m.group("idx") or m.group("trg") or m.group("ctab")
                table = clean_table(token)
                line = line_of(sql_text, m.start())
                if not TABLE_RE.fullmatch(table):
                    yield sql_rel, line, table, "?", "dynamic"
                    continue
                owner = owners.get(table)
                if owner and owner != sql_area:
                    yield sql_rel, line, table, owner, ""

    # Non-test .sql files of the areas (for example a query kept beside the code).
    for path in sorted(root.glob("crates/areas/**/*.sql")):
        rel = path.relative_to(root)
        if "target" in rel.parts or is_test_path(rel):
            continue
        area = file_area(rel)
        key = (rel.as_posix(), area)
        if key in seen_sql:
            continue
        seen_sql.add(key)
        text = path.read_text(encoding="utf-8")
        cleaned = strip_sql_comments(text)
        for m in WRITE.finditer(cleaned):
            token = m.group("ins") or m.group("del") or m.group("upd") or m.group("alter") \
                or m.group("drop") or m.group("idx") or m.group("trg") or m.group("ctab")
            table = clean_table(token)
            line = line_of(text, m.start())
            if not TABLE_RE.fullmatch(table):
                yield rel.as_posix(), line, table, "?", "dynamic"
                continue
            owner = owners.get(table)
            if owner and owner != area:
                yield rel.as_posix(), line, table, owner, ""

    # Migration SQL: writes and schema changes on another area's table.
    mig = migrations_dir(root)
    if mig.exists():
        for area_dir in sorted(p for p in mig.iterdir() if p.is_dir()):
            area = area_dir.name
            for sql in sorted(area_dir.glob("*.sql")):
                rel = sql.relative_to(root)
                text = sql.read_text(encoding="utf-8")
                cleaned = strip_sql_comments(text)
                for m in WRITE.finditer(cleaned):
                    token = m.group("ins") or m.group("del") or m.group("upd") or m.group("alter") \
                        or m.group("drop") or m.group("idx") or m.group("trg") or m.group("ctab")
                    table = clean_table(token)
                    line = line_of(text, m.start())
                    if not TABLE_RE.fullmatch(table):
                        yield rel.as_posix(), line, table, "?", "dynamic"
                        continue
                    owner = owners.get(table)
                    if owner and owner != area:
                        yield rel.as_posix(), line, table, owner, ""


def evaluate(root=ROOT, allow=None):
    """Applies the allow list; returns (bad count, output lines)."""
    if allow is None:
        allow = ALLOW
    found = list(cases(root))
    used = {}
    lines = []
    bad = 0
    for rel, line, table, owner, kind in found:
        if allowed(rel, line, table, used, allow):
            continue
        if kind == "dynamic":
            lines.append(f"{rel}:{line}: table {table} (dynamic or not readable table name)")
        else:
            lines.append(f"{rel}:{line}: table {table} (owner: {owner})")
        bad += 1
    for i, (p, t, count, why) in enumerate(allow):
        if used.get(i, 0) < count:
            lines.append(f"allow entry allows more writes than there are: {p}: {t} x{count} ({why})")
            bad += 1
    return bad, lines


def allowed(rel, line, table, used, allow=None):
    if allow is None:
        allow = ALLOW
    for i, (p, t, count, _why) in enumerate(allow):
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
    bad, lines = evaluate(ROOT, ALLOW)
    for line in lines:
        print(line)
    if bad:
        print(f"{bad} case(s) outside the allow list.")
        return 1
    print("no case outside the allow list.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
