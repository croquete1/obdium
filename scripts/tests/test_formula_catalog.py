import hashlib
import sqlite3
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from audit_formula_catalog import inventory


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


if __name__ == "__main__":
    unittest.main()
