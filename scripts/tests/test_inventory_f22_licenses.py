import hashlib
import importlib.util
import io
import json
import os
import subprocess
import sys
from pathlib import Path
import tarfile
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "inventory_f22_licenses",
    Path(__file__).resolve().parents[1] / "dependencies" / "inventory_f22_licenses.py",
)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class InventoryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "crate"
        self.root.mkdir()
        self.source = "registry+https://github.com/rust-lang/crates.io-index"
        self.entry = {"name": "fixture", "version": "1.0.0", "source": self.source, "checksum": "a" * 64}
        self.package = {**self.entry, "manifest_path": str(self.root / "Cargo.toml"), "license": "MIT", "id": "fixture-id"}
        self.lock = {"package": [self.entry]}
        self.metadata = {"packages": [self.package], "resolve": {"root": "fixture-id", "nodes": [{"id": "fixture-id", "deps": []}]}}

    def build(self, target=None):
        return MODULE.build_inventory(self.lock, self.metadata, target or self.metadata, "fixture-target")

    def test_inventory_and_hashes(self):
        (self.root / "LICENSE").write_text("fixture license", encoding="utf-8")
        (self.root / "LICENSES").mkdir()
        (self.root / "LICENSES" / "font.txt").write_text("fixture font", encoding="utf-8")
        report = self.build()
        row = report["packages"][0]
        self.assertEqual(report["locked_count"], 1)
        self.assertEqual(row["license"], "MIT")
        self.assertEqual(row["review_flags"], [])
        self.assertEqual([x["path"] for x in row["license_files"]], ["LICENSE", "LICENSES/font.txt"])
        self.assertEqual(len(row["license_files"][0]["sha256"]), 64)
        self.assertNotIn(str(self.root), str(report))

    def test_unresolved_lock_entry_preserved(self):
        self.lock["package"].append({"name": "inactive", "version": "0.1.0"})
        report = self.build()
        self.assertEqual(report["locked_count"], 2)
        self.assertIn("not_resolved_in_metadata", report["packages"][1]["review_flags"])
        self.assertEqual(report["packages"][1]["target_graph_roles"], [])

    def test_missing_license_flagged(self):
        self.package["license"] = None
        row = self.build()["packages"][0]
        self.assertIn("no_license_expression", row["review_flags"])
        self.assertIn("no_license_file_found", row["review_flags"])

    def test_outside_license_not_read(self):
        outside = self.root.parent / "LICENSE"
        outside.write_text("private fixture", encoding="utf-8")
        self.package["license_file"] = "../LICENSE"
        row = self.build()["packages"][0]
        self.assertEqual(row["license_files"], [])
        self.assertIn("license_file_unavailable_or_outside_package", row["review_flags"])

    def test_wrong_locked_identity_rejected(self):
        self.package["version"] = "9.0.0"
        with self.assertRaises(ValueError):
            self.build()

    def test_duplicate_identity_rejected(self):
        self.metadata["packages"].append(self.package.copy())
        with self.assertRaises(ValueError):
            self.build()

    def test_wrong_target_identity_rejected(self):
        with self.assertRaises(ValueError):
            self.build({**self.metadata, "packages": [{**self.package, "name": "wrong"}]})

    def test_graph_distinguishes_build_and_dev(self):
        child = {"name": "child", "version": "1.0.0"}
        self.lock["package"].append(child)
        self.metadata["packages"].append({**child, "id": "child-id", "manifest_path": str(self.root / "Cargo.toml"), "license": "MIT"})
        self.metadata["resolve"]["nodes"][0]["deps"] = [{"pkg": "child-id", "dep_kinds": [{"kind": "build"}, {"kind": "dev"}]}]
        self.metadata["resolve"]["nodes"].append({"id": "child-id", "deps": []})
        self.assertEqual(self.build()["packages"][0]["target_graph_roles"], ["build", "dev"])

    def test_missing_registry_checksum_flagged(self):
        self.entry.pop("checksum")
        self.assertIn("missing_registry_checksum", self.build()["packages"][0]["review_flags"])


class ProvenanceTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        base = Path(self.temp.name) / "registry"
        self.root = base / "src" / "index" / "fixture-1.0.0"
        self.root.mkdir(parents=True)
        self.archive = base / "cache" / "index" / "fixture-1.0.0.crate"
        self.archive.parent.mkdir(parents=True)
        self.package = {"manifest_path": str(self.root / "Cargo.toml"), "repository": "https://github.com/example/fixture"}
        self.entry = {"name": "fixture", "version": "1.0.0", "source": "registry+https://github.com/rust-lang/crates.io-index", "checksum": "a" * 64}
        self.vcs = {"git": {"sha1": "b" * 40}, "path_in_vcs": "crates/fixture"}

    def write_archive(self, entries):
        with tarfile.open(self.archive, "w:gz") as tar:
            for name, value in entries:
                content = value if isinstance(value, bytes) else json.dumps(value).encode()
                member = tarfile.TarInfo(name)
                member.size = len(content)
                tar.addfile(member, io.BytesIO(content))
        self.entry["checksum"] = hashlib.sha256(self.archive.read_bytes()).hexdigest()

    def write_vcs(self, value=None):
        self.write_archive([("fixture-1.0.0/.cargo_vcs_info.json", self.vcs if value is None else value)])

    def provenance(self):
        return MODULE.registry_provenance(self.package, self.entry)

    def test_verified_archive(self):
        self.write_vcs()
        row = self.provenance()
        self.assertEqual(row["status"], "verified_archive_vcs_hint")
        self.assertEqual(row["archive_sha256"], self.entry["checksum"])
        self.assertEqual(row["commit"], "b" * 40)
        self.assertEqual(row["path_in_vcs"], "crates/fixture")
        self.assertEqual(row["repository_hint"], self.package["repository"])
        self.assertNotIn(str(self.root), str(row))

    def test_missing_archive(self):
        self.assertEqual(self.provenance()["status"], "archive_missing")

    def test_checksum_mismatch(self):
        self.write_vcs()
        self.entry["checksum"] = "a" * 64
        self.assertEqual(self.provenance()["status"], "checksum_mismatch")

    def test_missing_vcs(self):
        self.write_archive([("fixture-1.0.0/README", b"fixture")])
        self.assertEqual(self.provenance()["status"], "vcs_missing")

    def test_duplicate_vcs(self):
        self.write_archive([("fixture-1.0.0/.cargo_vcs_info.json", self.vcs)] * 2)
        self.assertEqual(self.provenance()["status"], "invalid_vcs_metadata")

    def test_dirty_source(self):
        self.vcs["git"]["dirty"] = True
        self.write_vcs()
        self.assertEqual(self.provenance()["status"], "dirty_or_unknown_vcs")

    def test_path_escape(self):
        self.vcs["path_in_vcs"] = "../fixture"
        self.write_vcs()
        self.assertEqual(self.provenance()["status"], "invalid_vcs_metadata")

    def test_repository_credentials_not_logged(self):
        self.package["repository"] = "https://secret@example.com/fixture"
        self.write_vcs()
        self.assertIsNone(self.provenance()["repository_hint"])

    def test_non_registry(self):
        self.entry["source"] = None
        self.assertEqual(self.provenance()["status"], "not_registry_package")

    def test_invalid_identity(self):
        self.entry["name"] = "../fixture"
        self.assertEqual(self.provenance()["status"], "invalid_locked_identity")

    def test_wrong_layout(self):
        self.package["manifest_path"] = str(self.root.parent / "Cargo.toml")
        self.assertEqual(self.provenance()["status"], "unrecognized_registry_layout")

    def test_invalid_json(self):
        self.write_vcs(b"{")
        self.assertEqual(self.provenance()["status"], "archive_read_error")

    def test_nonobject_json(self):
        self.write_vcs([])
        self.assertEqual(self.provenance()["status"], "invalid_vcs_metadata")


class TargetGraphTests(unittest.TestCase):
    def setUp(self):
        self.graph = {
            "packages": [
                {"id": "root", "name": "app", "version": "1"},
                {"id": "child", "name": "child", "version": "1"},
            ],
            "resolve": {
                "root": "root",
                "nodes": [
                    {"id": "root", "deps": [{"pkg": "child", "dep_kinds": [{"kind": None}]}]},
                    {"id": "child", "deps": []},
                ],
            },
        }

    def test_valid(self):
        self.assertEqual(MODULE.target_roles(self.graph), {
            ("app", "1", None): {"normal"}, ("child", "1", None): {"normal"},
        })

    def test_duplicate_package_id(self):
        self.graph["packages"].append({"id": "child", "name": "wrong", "version": "1"})
        with self.assertRaises(ValueError):
            MODULE.target_roles(self.graph)

    def test_invalid_kind(self):
        for kind in ("", False, 0, "normal"):
            with self.subTest(kind=kind):
                self.graph["resolve"]["nodes"][0]["deps"][0]["dep_kinds"] = [{"kind": kind}]
                with self.assertRaises(ValueError):
                    MODULE.target_roles(self.graph)

    def test_empty_kinds(self):
        self.graph["resolve"]["nodes"][0]["deps"][0]["dep_kinds"] = []
        with self.assertRaises(ValueError):
            MODULE.target_roles(self.graph)

    def test_missing_kind(self):
        self.graph["resolve"]["nodes"][0]["deps"][0]["dep_kinds"] = [{}]
        with self.assertRaises(ValueError):
            MODULE.target_roles(self.graph)

    def test_roles(self):
        self.graph["resolve"]["nodes"][0]["deps"][0]["dep_kinds"] = [
            {"kind": "build"}, {"kind": "dev"},
        ]
        self.assertEqual(MODULE.target_roles(self.graph)[("child", "1", None)], {"build", "dev"})


    def test_duplicate_identity_with_distinct_ids(self):
        self.graph["packages"].append({**self.graph["packages"][1], "id": "alias"})
        self.graph["resolve"]["nodes"].append({"id": "alias", "deps": []})
        self.graph["resolve"]["nodes"][0]["deps"].append({"pkg": "alias", "dep_kinds": [{"kind": "dev"}]})
        with self.assertRaisesRegex(ValueError, "ambiguous package identity"):
            MODULE.target_roles(self.graph)

    def test_distinct_versions_are_not_duplicates(self):
        self.graph["packages"].append({**self.graph["packages"][1], "id": "other", "version": "2"})
        self.graph["resolve"]["nodes"].append({"id": "other", "deps": []})
        self.graph["resolve"]["nodes"][0]["deps"].append({"pkg": "other", "dep_kinds": [{"kind": "dev"}]})
        self.assertEqual(MODULE.target_roles(self.graph)[("child", "2", None)], {"dev"})

    def test_missing_graph_identity(self):
        self.graph["packages"].pop()
        with self.assertRaisesRegex(ValueError, "target graph node has no package"):
            MODULE.target_roles(self.graph)

    def test_dangling_edge(self):
        self.graph["resolve"]["nodes"][0]["deps"][0]["pkg"] = "absent"
        with self.assertRaisesRegex(ValueError, "dependency refers to missing target graph node"):
            MODULE.target_roles(self.graph)


class LicenseCandidateTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name) / "crate"
        self.root.mkdir()
        self.package = {"manifest_path": str(self.root / "Cargo.toml")}
        (self.root / "LICENSE").write_text("fixture license", encoding="utf-8")
        self.expected = [{"path": "LICENSE", "sha256": hashlib.sha256(b"fixture license").hexdigest()}]
        self.outside = self.root.parent / "outside"
        self.outside.mkdir()
        (self.outside / "NOTICE").write_text("private fixture", encoding="utf-8")

    def assert_unresolved(self):
        self.assertEqual(MODULE.license_files(self.package), (self.expected, True))

    @unittest.skipIf(os.name == "nt", "POSIX symlink fixture; Windows creation requires privileges")
    def test_external_directory_link(self):
        (self.root / "LICENSES").symlink_to(self.outside, target_is_directory=True)
        self.assert_unresolved()

    @unittest.skipIf(os.name == "nt", "POSIX symlink fixture; Windows creation requires privileges")
    def test_nested_directory_link(self):
        folder = self.root / "LICENSES"
        folder.mkdir()
        (folder / "external").symlink_to(self.outside, target_is_directory=True)
        self.assert_unresolved()

    @unittest.skipIf(os.name == "nt", "POSIX symlink fixture; Windows creation requires privileges")
    def test_dangling_license_link(self):
        (self.root / "NOTICE").symlink_to(self.root / "missing")
        self.assert_unresolved()

    @unittest.skipIf(os.name == "nt", "POSIX symlink fixture; Windows creation requires privileges")
    def test_cyclic_license_link(self):
        link = self.root / "COPYING"
        link.symlink_to(link)
        self.package["license_file"] = "COPYING"
        self.assert_unresolved()

    def test_valid_nested_file(self):
        folder = self.root / "LICENSES"
        folder.mkdir()
        (folder / "font.txt").write_text("font", encoding="utf-8")
        files, unresolved = MODULE.license_files(self.package)
        self.assertFalse(unresolved)
        self.assertEqual([x["path"] for x in files], ["LICENSE", "LICENSES/font.txt"])

    def test_declared_aliases_are_reported_once_and_sorted_by_path(self):
        folder = self.root / "LICENSES"
        folder.mkdir()
        notice = self.root / "NOTICE"
        notice.write_bytes(b"fixture notice")
        expected = self.expected + [{"path": "NOTICE", "sha256": hashlib.sha256(b"fixture notice").hexdigest()}]
        for declared in ("LICENSES/../LICENSE", str(folder / ".." / "LICENSE"), "LICENSES/../NOTICE"):
            with self.subTest(declared=declared):
                self.package["license_file"] = declared
                self.assertEqual(MODULE.license_files(self.package), (expected, False))

    def test_distinct_names_with_identical_content_are_preserved(self):
        original = self.root / "LICENSE"
        copy = self.root / "COPYING"
        copy.write_bytes(original.read_bytes())
        self.assertEqual(MODULE.license_files(self.package), (
            [{"path": "COPYING", "sha256": self.expected[0]["sha256"]}, *self.expected], False,
        ))

    def test_hardlink_names_are_preserved(self):
        try:
            os.link(self.root / "LICENSE", self.root / "NOTICE")
        except OSError as error:
            self.skipTest(f"hard links unavailable in fixture: {error.errno}")
        self.assertEqual(MODULE.license_files(self.package), (
            self.expected + [{"path": "NOTICE", "sha256": self.expected[0]["sha256"]}], False,
        ))

    def test_unavailable_declared_candidate_retains_valid_license(self):
        self.package["license_file"] = "missing/../MISSING-LICENSE"
        self.assert_unresolved()

    def test_cli_reports_one_canonical_license(self):
        (self.root / "LICENSES").mkdir()
        lock = self.root / "Cargo.lock"
        lock.write_text('[[package]]\nname = "fixture"\nversion = "1.0.0"\n', encoding="utf-8")
        metadata = self.root / "metadata.json"
        package = {**self.package, "id": "fixture", "name": "fixture", "version": "1.0.0",
                   "license_file": "LICENSES/../LICENSE", "license": "MIT"}
        metadata.write_text(json.dumps({"packages": [package], "resolve": {
            "root": "fixture", "nodes": [{"id": "fixture", "deps": []}],
        }}), encoding="utf-8")
        result = subprocess.run([sys.executable, "-B", str(SPEC.origin), "--lock", str(lock),
                                 "--metadata", str(metadata), "--target-metadata", str(metadata),
                                 "--target", "synthetic"], capture_output=True, text=True, check=True)
        rows = [json.loads(line.split(" ", 1)[1]) for line in result.stdout.splitlines()
                if line.startswith("F22_LICENSE_PACKAGE ")]
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["license_files"], self.expected)
        self.assertEqual(rows[0]["review_flags"], [])
        self.assertNotIn(str(self.root), result.stdout)

    def test_external_declared_path(self):
        self.package["license_file"] = "../outside/NOTICE"
        self.assert_unresolved()

    @unittest.skipUnless(hasattr(os, "mkfifo"), "POSIX FIFO required")
    def test_fifo_not_read(self):
        os.mkfifo(self.root / "NOTICE")
        self.assert_unresolved()


if __name__ == "__main__":
    unittest.main()
