"""Guard Cargo cache keys against cross-workspace fallback restores."""
import re
import unittest
from pathlib import Path


WORKSPACES = {
    ".github/workflows/ci.yml": "backend -> target",
    ".github/workflows/core-probe.yml": "backend/core -> target",
    ".github/workflows/slint-preview.yml": "experiments/slint-preview -> target",
}


def cache_settings(contents):
    step = re.search(
        r"(?ms)^      - name: Cache Cargo dependencies\n(.*?)(?=^      - |\Z)",
        contents,
    )
    if not step:
        return None
    workspaces = re.findall(r"(?m)^          workspaces: (.+)$", step[1])
    keys = re.findall(r"(?m)^          shared-key: (.+)$", step[1])
    if len(workspaces) != 1 or len(keys) != 1:
        return None
    return workspaces[0], keys[0]


def validate_cache_isolation(workflows):
    errors = []
    keys = []
    for path, expected_workspace in WORKSPACES.items():
        settings = cache_settings(workflows.get(path, ""))
        if settings is None:
            errors.append(f"{path}: expected exactly one Cargo cache step")
            continue
        workspace, key = settings
        if workspace != expected_workspace:
            errors.append(f"{path}: unexpected cached workspace {workspace!r}")
        keys.append(key)
    if len(keys) == len(WORKSPACES) and len(set(keys)) != len(keys):
        errors.append("Cargo cache shared-key values must be unique per workspace")
    return errors


class CargoCacheIsolationTests(unittest.TestCase):
    def test_repository_workspaces_use_distinct_cache_keys(self):
        root = Path(__file__).resolve().parents[2]
        workflows = {
            path: (root / path).read_text(encoding="utf-8")
            for path in WORKSPACES
        }
        self.assertEqual(validate_cache_isolation(workflows), [])

    def test_shared_key_reuse_is_rejected(self):
        root = Path(__file__).resolve().parents[2]
        workflows = {
            path: (root / path).read_text(encoding="utf-8").replace(
                f"shared-key: rust-1.100.0-{suffix}",
                "shared-key: rust-1.100.0-shared",
            )
            for path, suffix in (
                (".github/workflows/ci.yml", "tauri"),
                (".github/workflows/core-probe.yml", "core"),
                (".github/workflows/slint-preview.yml", "slint"),
            )
        }
        self.assertIn(
            "Cargo cache shared-key values must be unique per workspace",
            validate_cache_isolation(workflows),
        )


if __name__ == "__main__":
    unittest.main()
