import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_bincode_candidate import REGISTRY, check_audits, check_locks


def package(name, version, **fields):
    return {"name": name, "version": version, "source": REGISTRY, **fields}


def warning(name, version, advisory):
    return {"package": package(name, version), "advisory": {"id": advisory}}


class BincodeCandidateTests(unittest.TestCase):
    def setUp(self):
        common = package("i-slint-compiler", "1.19.1", dependencies=["typed-index-collections"])
        self.before = {"package": [common, package("typed-index-collections", "3.5.0"),
                                   package("bincode", "2.0.1"), package("unty", "0.0.4")]}
        self.after = {"package": [copy.deepcopy(common), package("typed-index-collections", "3.2.3")]}
        self.audit_before = {"vulnerabilities": {"count": 0}, "warnings": {"unmaintained": [
            warning("bincode", "2.0.1", "RUSTSEC-2025-0141"),
            warning("pin-utils", "0.1.1", "RUSTSEC-2026-0441")]}}
        self.audit_after = copy.deepcopy(self.audit_before)
        self.audit_after["warnings"]["unmaintained"].pop(0)

    def test_only_expected_lock_delta(self):
        self.assertEqual(check_locks(self.before, self.after)["removed"], ["bincode", "unty"])

    def test_reject_retained_package_wrong_version_or_source(self):
        for package_entry in (package("bincode", "2.0.1"), package("unty", "0.0.4"),
                              package("typed-index-collections", "3.2.2")):
            with self.subTest(package=package_entry):
                candidate = copy.deepcopy(self.after)
                candidate["package"].append(package_entry)
                with self.assertRaises(ValueError):
                    check_locks(self.before, candidate)
        self.after["package"][1]["source"] = "git+https://example.invalid/repo"
        with self.assertRaises(ValueError):
            check_locks(self.before, self.after)

    def test_reject_unrelated_package_record_changes(self):
        self.after["package"][0]["dependencies"].append("unexpected")
        with self.assertRaises(ValueError):
            check_locks(self.before, self.after)

    def test_observed_bindgen_syn_edge(self):
        for lock in (self.before, self.after):
            lock["package"].extend([package("syn", "3.0.10"), package("syn", "2.0.119")])
        self.before["package"].append(package("bindgen", "0.73.2", checksum="fixture",
                                              dependencies=["quote", "syn 3.0.10"]))
        self.after["package"].append(package("bindgen", "0.73.2", checksum="fixture",
                                             dependencies=["quote", "syn 2.0.119"]))
        result = check_locks(self.before, self.after)
        self.assertTrue(result["bindgen_syn_edge_changed"])
        self.after["package"][-1]["dependencies"].append("unexpected")
        with self.assertRaises(ValueError):
            check_locks(self.before, self.after)
        self.after["package"][-1]["dependencies"].pop()
        self.after["package"][-1]["checksum"] = "different"
        with self.assertRaises(ValueError):
            check_locks(self.before, self.after)
        self.after["package"][-1]["checksum"] = "fixture"
        self.after["package"][-2]["checksum"] = "different"
        with self.assertRaises(ValueError):
            check_locks(self.before, self.after)

    def test_remove_exact_advisory_but_keep_audit_red(self):
        result = check_audits(self.audit_before, self.audit_after)
        self.assertEqual(result["remaining_warning_count"], 1)
        self.assertFalse(result["strict_audit_clean"])

    def test_reject_added_or_unexpectedly_removed_warning(self):
        for entries in ([], self.audit_before["warnings"]["unmaintained"],
                        [warning("other", "1.0.0", "RUSTSEC-test")]):
            candidate = {"vulnerabilities": {"count": 0}, "warnings": {"unmaintained": entries}}
            with self.subTest(entries=entries), self.assertRaises(ValueError):
                check_audits(self.audit_before, candidate)

    def test_reject_new_vulnerability(self):
        self.audit_after["vulnerabilities"]["count"] = 1
        with self.assertRaises(ValueError):
            check_audits(self.audit_before, self.audit_after)


if __name__ == "__main__":
    unittest.main()
