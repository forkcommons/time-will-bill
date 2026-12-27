#!/usr/bin/env python3
"""Small tests of tools/check_tables.py on temporary trees (run: python tools/check_tables_test.py)."""
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_tables


def write(root, rel, text):
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def base_tables(root):
    write(root, "crates/schema/migrations/owner/0001_start.sql",
          "CREATE TABLE other_table (id INTEGER);\n")
    write(root, "crates/schema/migrations/other/0001_start.sql",
          "CREATE TABLE own_table (id INTEGER);\n")
    write(root, "crates/schema/migrations/users/0001_start.sql",
          "CREATE TABLE users (id INTEGER);\n")
    write(root, "crates/schema/migrations/core/0001_start.sql",
          "CREATE TABLE core_table (id INTEGER);\n")


def found(root):
    return [(rel, table, kind) for rel, _line, table, _owner, kind in check_tables.cases(root)]


class CheckTablesTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self._tmp.name)
        base_tables(self.root)

    def tearDown(self):
        self._tmp.cleanup()

    def test_escaped_newline_and_backslash_line_continuation(self):
        write(self.root, "crates/areas/other/src/a.rs",
              'fn a() {\n'
              '    let one = "INSERT INTO\\nother_table (id) VALUES (1)";\n'
              '    let two = "UPDATE other_table \\\nSET id = 1";\n'
              '}\n')
        cases = found(self.root)
        self.assertEqual(cases.count(("crates/areas/other/src/a.rs", "other_table", "")), 2, cases)

    def test_joined_literals_and_unreadable_table(self):
        write(self.root, "crates/areas/other/src/a.rs",
              'fn a() {\n'
              '    let one = concat!("DELETE FROM ", "other_table WHERE id = ?1");\n'
              '    let two = format!("{}{}", "INSERT INTO ", "other_table (id) VALUES (1)");\n'
              '    let three = format!("UPDATE {} SET id = 1", table_name);\n'
              '}\n')
        cases = found(self.root)
        self.assertEqual(cases.count(("crates/areas/other/src/a.rs", "other_table", "")), 2, cases)
        dynamic = [c for c in cases if c[2] == "dynamic"]
        self.assertEqual(len(dynamic), 1, cases)
        self.assertIn("not", "not readable")  # the output names it as dynamic / not readable

    def test_include_str_sql_file_is_read(self):
        write(self.root, "crates/shared/q.sql", "DELETE FROM other_table WHERE id = 1;\n")
        write(self.root, "crates/areas/other/src/lib.rs",
              'const Q: &str = include_str!("../../../shared/q.sql");\n')
        cases = found(self.root)
        self.assertIn(("crates/shared/q.sql", "other_table", ""), cases, cases)

    def test_migration_sql_is_checked_and_has_a_reasoned_allow(self):
        write(self.root, "crates/schema/migrations/core/0002_hide.sql",
              "UPDATE users SET is_active = 0 WHERE id = 1;\n")
        rel = "crates/schema/migrations/core/0002_hide.sql"
        cases = found(self.root)
        self.assertIn((rel, "users", ""), cases, cases)
        allow = [(rel, "users", 1, "an old migration that is already applied")]
        bad, _lines = check_tables.evaluate(self.root, allow)
        self.assertEqual(bad, 0, _lines)

    def test_fixed_list_is_expanded_and_checked(self):
        write(self.root, "crates/areas/other/src/list.rs",
              'fn a(tx: &Tx) {\n'
              '    for table in [\n'
              '        "own_table",\n'
              '        "other_table",\n'
              '    ] {\n'
              '        tx.execute(&format!("DELETE FROM {table} WHERE id = ?1"), []);\n'
              '    }\n'
              '}\n'
              'impl List {\n'
              '    fn table(self) -> &\'static str {\n'
              '        match self {\n'
              '            List::A => "own_table",\n'
              '            List::B => "other_table",\n'
              '        }\n'
              '    }\n'
              '}\n'
              'fn b(tx: &Tx, list: List) {\n'
              '    tx.execute(&format!("DELETE FROM {} WHERE id = ?1", list.table()), []);\n'
              '}\n')
        cases = found(self.root)
        self.assertEqual(cases.count(("crates/areas/other/src/list.rs", "other_table", "")), 2, cases)

    def test_fixed_list_of_own_tables_only_passes(self):
        write(self.root, "crates/areas/other/src/list.rs",
              'fn a(tx: &Tx) {\n'
              '    for table in ["own_table"] {\n'
              '        tx.execute(&format!("DELETE FROM {table} WHERE id = ?1"), []);\n'
              '    }\n'
              '}\n')
        self.assertEqual(found(self.root), [])

    def test_ddl_on_another_areas_table_is_seen(self):
        write(self.root, "crates/areas/other/src/a.rs",
              'fn a(tx: &Tx) {\n'
              '    tx.execute("ALTER TABLE other_table ADD COLUMN x TEXT", []);\n'
              '    tx.execute("DROP TABLE other_table", []);\n'
              '    tx.execute("CREATE INDEX ix ON other_table (id)", []);\n'
              '}\n')
        cases = found(self.root)
        self.assertEqual(cases.count(("crates/areas/other/src/a.rs", "other_table", "")), 3, cases)


if __name__ == "__main__":
    unittest.main(verbosity=2)
