import hashlib
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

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

    def inventory_with_size_hint(self, hint, reads=None):
        if reads is None:
            reads = []
        real = self.path.open("rb")

        class Reader:
            def __enter__(self):
                return self

            def __exit__(self, *_args):
                real.close()

            def fileno(self):
                return real.fileno()

            def read(self, size=-1):
                reads.append(size)
                return real.read(size)

        with patch.object(Path, "open", return_value=Reader()), patch.object(os, "fstat") as metadata:
            if isinstance(hint, OSError):
                metadata.side_effect = hint
            else:
                metadata.return_value = SimpleNamespace(st_size=hint)
            try:
                return inventory(self.path), reads
            finally:
                real.close()

    def test_snapshot_size_hint_is_not_an_authority(self):
        self.insert([("22F400", "A", "RPM")])
        before = self.path.read_bytes()
        size = len(before)
        limit = MAX_DATABASE_BYTES + 1
        cases = (
            (size, [size + 1]),
            (0, [1, limit - 1]),
            (-1, [1, limit - 1]),
            (size - 1, [size, limit - size]),
            (size + 100, [size + 101]),
            (limit + 100, [limit]),
            (OSError("metadata unavailable"), [limit]),
        )
        expected = inventory(self.path)
        for hint, expected_reads in cases:
            with self.subTest(hint=hint):
                result, reads = self.inventory_with_size_hint(hint)
                self.assertEqual(reads, expected_reads)
                self.assertEqual(result, expected)
        self.assertEqual(self.path.read_bytes(), before)

    def test_stale_small_hint_cannot_bypass_snapshot_limit(self):
        with self.path.open("r+b") as stream:
            stream.truncate(MAX_DATABASE_BYTES + 1)
        reads = []
        with self.assertRaisesRegex(ValueError, "Unexpected catalogue size"):
            self.inventory_with_size_hint(1, reads)
        self.assertEqual(reads, [2, MAX_DATABASE_BYTES - 1])

    def test_stale_hint_at_exact_limit(self):
        self.insert([("22F400", "A", "RPM")])
        before = self.path.read_bytes()
        size = len(before)
        expected = inventory(self.path)
        with patch("audit_formula_catalog.MAX_DATABASE_BYTES", size):
            result, reads = self.inventory_with_size_hint(1)
            self.assertEqual(reads, [2, size - 1])
            self.assertEqual(result, expected)
            with self.path.open("ab") as stream:
                stream.write(b"x")
            with self.assertRaisesRegex(ValueError, "Unexpected catalogue size"):
                self.inventory_with_size_hint(1)

    def test_large_hint_does_not_hide_empty_snapshot(self):
        self.path.write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "Unexpected catalogue size"):
            self.inventory_with_size_hint(MAX_DATABASE_BYTES + 100)

    def test_aggregate_retains_counts_at_the_row_limit(self):
        rows = [("22F400", "A", "RPM"), ("22f401", "A", "RPM"),
                ("custom", "SIN(A)", "unit"), ("custom", "B+1", "unit")]
        self.insert(rows * (MAX_ROWS // len(rows)))
        before = self.path.read_bytes()
        result = inventory(self.path)
        self.assertEqual(result["rows"], MAX_ROWS)
        self.assertEqual(result["distinct_pids"], 3)
        self.assertEqual(result["distinct_formulas"], 3)
        self.assertEqual(result["compact_mode22_rows"], MAX_ROWS // 2)
        self.assertEqual(result["arithmetic_character_rows"], 3 * MAX_ROWS // 4)
        self.assertEqual(result["unit_labels"], {"RPM": MAX_ROWS // 2, "unit": MAX_ROWS // 2})
        self.assertEqual(result["sha256"], hashlib.sha256(before).hexdigest())
        self.assertEqual(self.path.read_bytes(), before)

    def test_cli_writes_no_partial_report_after_invalid_late_row(self):
        self.insert([("22F400", "A", "RPM")] * 100)
        command = [sys.executable, "-I", "-B", str(Path(__file__).resolve().parents[1] /
                                                   "audit_formula_catalog.py"), str(self.path)]
        before = self.path.read_bytes()
        result = subprocess.run(command, capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), inventory(self.path))
        self.assertEqual(self.path.read_bytes(), before)
        self.insert([("invalid", None, "unit")])
        failed = subprocess.run(command, capture_output=True, timeout=10)
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(failed.stdout, b"")
        self.assertIn(b"Cannot audit catalogue. Check the file, schema and limits.", failed.stderr)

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
