import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from native_license_inventory import inventory


def fixture():
    lock = {"package": [
        {"name": "app", "version": "0.1.0"},
        {"name": "lib", "version": "1.0.0", "source": "registry+fixture"},
        {"name": "lib", "version": "2.0.0", "source": "registry+fixture"},
        {"name": "optional", "version": "1.0.0"},
        {"name": "metadata", "version": "1.0.0"},
    ]}
    metadata = {"version": 1, "packages": [
        dict(lock["package"][0], id="app", license="GPL-3.0-only"),
        dict(lock["package"][1], id="lib1", license="MIT OR Apache-2.0"),
        dict(lock["package"][2], id="lib2", license_file="LICENSE"),
        dict(lock["package"][4], id="metadata", license=" "),
    ], "resolve": {"nodes": [{"id": "app"}, {"id": "lib1"}, {"id": "lib2"}]}}
    return metadata, lock


class InventoryTests(unittest.TestCase):
    def test_complete_lock_with_distinct_versions_and_optional_entries(self):
        report = inventory(*fixture())
        self.assertEqual(report["locked_packages"], 5)
        self.assertEqual(report["coverage"], {"resolved": 3, "lock-only": 1, "metadata-only": 1})
        self.assertEqual(report["without_expression"], 3)
        self.assertEqual(report["license_file_declarations"], 1)
        self.assertEqual(report["declared_expressions"]["MIT OR Apache-2.0"], 1)
        self.assertEqual([row["version"] for row in report["packages"] if row["name"] == "lib"],
                         ["1.0.0", "2.0.0"])

    def test_no_deps_metadata_is_rejected(self):
        metadata, lock = fixture()
        metadata["resolve"] = None
        with self.assertRaises(ValueError):
            inventory(metadata, lock)

    def test_metadata_not_in_lock_is_rejected(self):
        metadata, lock = fixture()
        metadata["packages"][1]["version"] = "99.0.0"
        with self.assertRaises(ValueError):
            inventory(metadata, lock)

    def test_duplicate_lock_identity_is_rejected(self):
        metadata, lock = fixture()
        lock["package"].append(lock["package"][1].copy())
        with self.assertRaises(ValueError):
            inventory(metadata, lock)

    def test_unknown_resolved_id_is_rejected(self):
        metadata, lock = fixture()
        metadata["resolve"]["nodes"].append({"id": "unknown"})
        with self.assertRaises(ValueError):
            inventory(metadata, lock)


if __name__ == "__main__":
    unittest.main()
