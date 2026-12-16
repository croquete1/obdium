"""Keep the House Rules check applicable after a PR base edit."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/house-rules.yml"
REQUIRED_TYPES = {"opened", "synchronize", "reopened", "edited"}


def pull_request_types(workflow):
    # The repository uses a block event mapping and an inline activity list.
    # Fail closed if that contract changes; do not silently assume defaults.
    match = re.search(r"(?m)^on:\n((?: +[^\n]*\n)+)", workflow)
    if match is None:
        return set()
    event = re.search(r"(?m)^  pull_request:\n((?: {4,}[^\n]*\n)+)", match[1])
    if event is None:
        return set()
    types = re.search(r"(?m)^    types: \[([^\]\n]+)\][ \t]*$", event[1])
    return {item.strip() for item in types[1].split(",")} if types else set()


class HouseRulesTriggerTests(unittest.TestCase):
    def test_actual_workflow_revalidates_edited_prs(self):
        self.assertTrue(REQUIRED_TYPES <= pull_request_types(WORKFLOW.read_text(encoding="utf-8")))

    def test_missing_edited_or_implicit_defaults_do_not_satisfy_contract(self):
        for config in ("on:\n  pull_request:\n  push:\n",
                       "on:\n  pull_request:\n    types: [opened, synchronize, reopened]\n"):
            with self.subTest(config=config):
                self.assertFalse(REQUIRED_TYPES <= pull_request_types(config))

    def test_other_events_cannot_satisfy_pull_request_contract(self):
        config = "on:\n  pull_request:\n  other:\n    types: [opened, synchronize, reopened, edited]\n"
        self.assertFalse(REQUIRED_TYPES <= pull_request_types(config))
