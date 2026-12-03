import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_pin_project_candidate import REGISTRY, check_audits, check_locks


def package(name, version, checksum):
    return {"name": name, "version": version, "source": REGISTRY, "checksum": checksum}


def warning(name, version):
    return {"package": {"name": name, "version": version}, "advisory": None}


class PinProjectCandidateTests(unittest.TestCase):
    def setUp(self):
        self.before = {"version": 4, "package": [package("pin-project-lite", "0.2.18", "a" * 64),
                                                 package("tokio", "1.54.1", "b" * 64)]}
        self.after = copy.deepcopy(self.before)
        self.after["package"][0].update(version="0.2.17", checksum="c" * 64)
        self.audit_before = {"vulnerabilities": {"count": 0}, "warnings": {"yanked": [
            warning("pin-project-lite", "0.2.18"), warning("other", "1.0.0")]}}
        self.audit_after = copy.deepcopy(self.audit_before)
        self.audit_after["warnings"]["yanked"].pop(0)

    def test_exact_lock_change(self):
        self.assertEqual(check_locks(self.before, self.after)["after_version"], "0.2.17")

    def test_reject_wrong_version_source_checksum_or_extra_fields(self):
        for fields in ({"version": "0.2.16"}, {"source": "git+https://example.invalid/repo"},
                       {"checksum": "a" * 64}, {"checksum": "bad"}, {"dependencies": ["other"]}):
            candidate = copy.deepcopy(self.after)
            candidate["package"][0].update(fields)
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                check_locks(self.before, candidate)

    def test_reject_unrelated_package_or_header_change(self):
        for change in (lambda lock: lock.update(version=3),
                       lambda lock: lock["package"][1].update(checksum="d" * 64),
                       lambda lock: lock["package"].append(package("other", "1.0.0", "d" * 64))):
            candidate = copy.deepcopy(self.after)
            change(candidate)
            with self.assertRaises(ValueError):
                check_locks(self.before, candidate)

    def test_exact_warning_removal(self):
        result = check_audits(self.audit_before, self.audit_after)
        self.assertEqual(result["remaining_warning_count"], 1)
        self.assertFalse(result["strict_audit_clean"])
        self.audit_before["warnings"]["yanked"].pop()
        self.audit_after["warnings"] = {}
        self.assertTrue(check_audits(self.audit_before, self.audit_after)["strict_audit_clean"])

    def test_reject_yanked_replacement_or_other_warning_change(self):
        for entries in ([], self.audit_before["warnings"]["yanked"],
                        [warning("pin-project-lite", "0.2.17"), warning("other", "1.0.0")]):
            candidate = {"vulnerabilities": {"count": 0}, "warnings": {"yanked": entries}}
            with self.subTest(entries=entries), self.assertRaises(ValueError):
                check_audits(self.audit_before, candidate)

    def test_reject_vulnerability(self):
        self.audit_after["vulnerabilities"]["count"] = 1
        with self.assertRaises(ValueError):
            check_audits(self.audit_before, self.audit_after)


if __name__ == "__main__":
    unittest.main()
