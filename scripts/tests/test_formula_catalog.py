import hashlib
import sqlite3
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from audit_formula_catalog import MAX_DATABASE_BYTES, MAX_ROWS, inventory


class FormulaCatalogTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name) / "fixture.sqlite"
        with closing(sqlite3.connect(self.path)) as db, db:
            db.execute("CREATE TABLE vehicle_pids(pid TEXT, equation TEXT, unit TEXT)")

    def insert(self, rows):
        with closing(sqlite3.connect(self.path)) as db, db:
            db.executemany("INSERT INTO vehicle_pids VALUES (?, ?, ?)", rows)

    def test_inventory_counts_and_preserves_bytes(self):
        self.insert([
            ("22F40D", "A-40", "deg"),
            ("22F40E", "A-40", "Percent"),
            ("22F40F", "A+B", "Percent"),
            ("invalid", "SIN(A)", "RPM"),
        ])
        before = self.path.read_bytes()
        result = inventory(self.path)
        self.assertEqual(result["rows"], 4)
        self.assertEqual(result["distinct_pids"], 4)
        self.assertEqual(result["distinct_formulas"], 3)
        self.assertEqual(result["compact_mode22_rows"], 3)
        self.assertEqual(result["arithmetic_character_rows"], 3)
        self.assertEqual(result["unit_labels"], {"Percent": 2, "RPM": 1, "deg": 1})
        self.assertEqual(result["sha256"], hashlib.sha256(before).hexdigest())
        self.assertEqual(self.path.read_bytes(), before)

    def test_null_field_is_rejected(self):
        self.insert([("22F400", None, "RPM")])
        with self.assertRaises(ValueError):
            inventory(self.path)

    def test_empty_catalogue_is_rejected(self):
        with self.assertRaises(ValueError):
            inventory(self.path)

    def test_corrupt_database_is_rejected(self):
        self.path.write_bytes(b"not a database")
        with self.assertRaises(sqlite3.DatabaseError):
            inventory(self.path)

    def test_view_cannot_replace_the_catalogue(self):
        with closing(sqlite3.connect(self.path)) as db, db:
            db.execute("DROP TABLE vehicle_pids")
            db.execute("CREATE VIEW vehicle_pids AS SELECT '22F400' pid, 'A' equation, 'RPM' unit")
        with self.assertRaises(ValueError):
            inventory(self.path)

    def test_oversized_input_is_rejected(self):
        with self.path.open("r+b") as stream:
            stream.truncate(MAX_DATABASE_BYTES + 1)
        with self.assertRaises(ValueError):
            inventory(self.path)

    def test_row_limit_is_enforced(self):
        self.insert([("22F400", "A", "RPM")] * (MAX_ROWS + 1))
        with self.assertRaises(ValueError):
            inventory(self.path)

    def test_invalid_fields_are_rejected(self):
        for value in (" ", "A" * 513, b"RPM", "A\x00B"):
            with self.subTest(value=value):
                self.insert([("22F400", value, "RPM")])
                with self.assertRaises(ValueError):
                    inventory(self.path)
                with closing(sqlite3.connect(self.path)) as db, db:
                    db.execute("DELETE FROM vehicle_pids")

    def test_bundled_snapshot(self):
        path = Path(__file__).resolve().parents[2] / "backend/data/model-pids.sqlite"
        result = inventory(path)
        self.assertEqual(result["rows"], 127)
        self.assertEqual(result["distinct_pids"], 127)
        self.assertEqual(result["distinct_formulas"], 4)
        self.assertEqual(len(result["unit_labels"]), 7)
        self.assertEqual(result["compact_mode22_rows"], 127)


if __name__ == "__main__":
    unittest.main()
