"""Keep CI checks applicable after a PR base edit."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/house-rules.yml"
ROOT = WORKFLOW.parents[2]
REQUIRED_TYPES = {"opened", "synchronize", "reopened", "edited"}
EDITED_BASE_FILTER = "if: github.event.action != 'edited' || github.event.changes.base.ref != null"
PATH_FILTERED_JOBS = {
    ".github/workflows/core-probe.yml": ("format", "core"),
    ".github/workflows/slint-preview.yml": ("format", "native"),
    ".github/workflows/linux-package-install.yml": ("build-packages", "install-ubuntu", "install-fedora"),
    ".github/workflows/dependency-refresh.yml": ("preview",),
}
FILTERED_JOBS = {
    **PATH_FILTERED_JOBS,
    ".github/workflows/ci.yml": ("format", "rust", "frontend", "documentation"),
    ".github/workflows/house-rules.yml": ("governance",),
    ".github/workflows/rust-format-preflight.yml": ("format",),
    ".github/workflows/main-push-evidence.yml": ("evidence", "fixtures"),
}


def pull_request_types(workflow, *, with_paths=False):
    # The repository uses a block event mapping and an inline activity list.
    # Fail closed if that contract changes; do not silently assume defaults.
    # Blank lines and full-line comments do not end a YAML mapping.
    workflow = "\n".join(line for line in workflow.splitlines()
                         if line.strip() and not line.lstrip().startswith("#")) + "\n"
    if len(re.findall(r"(?m)^on:", workflow)) != 1:
        return set()
    match = re.search(r"(?m)^on:\n((?: +[^\n]*\n)+)", workflow)
    if match is None:
        return set()
    if len(re.findall(r"(?m)^  pull_request:", match[1])) != 1:
        return set()
    event = re.search(r"(?m)^  pull_request:\n((?: {4,}[^\n]*\n)+)", match[1])
    if event is None:
        return set()
    # Keep the event broad enough for retargeting; job conditions filter text edits.
    # Reject duplicate keys as well as filters; this is a narrow contract,
    # not a general YAML parser.
    suffix = r"    paths:\n(?:      - [^\n]+\n)+" if with_paths else ""
    types = re.fullmatch(r"    types: \[([^\]\n]+)\][ \t]*\n" + suffix, event[1])
    return {item.strip() for item in types[1].split(",")} if types else set()


def has_edited_base_filter(workflow, job_name):
    job = re.search(
        rf"(?ms)^  {re.escape(job_name)}:\n(?P<body>.*?)(?=^  [a-z][a-z0-9_-]*:\n|\Z)",
        workflow,
    )
    return job is not None and f"    {EDITED_BASE_FILTER}" in job["body"].splitlines()


class HouseRulesTriggerTests(unittest.TestCase):
    def test_actual_workflow_revalidates_edited_prs(self):
        self.assertTrue(REQUIRED_TYPES <= pull_request_types(WORKFLOW.read_text(encoding="utf-8")))

    def test_path_filtered_workflows_revalidate_base_changes(self):
        for path in PATH_FILTERED_JOBS:
            with self.subTest(path=path):
                workflow = (ROOT / path).read_text(encoding="utf-8")
                self.assertTrue(REQUIRED_TYPES <= pull_request_types(workflow, with_paths=True))
                removed = workflow.replace(", edited]", "]")
                self.assertFalse(REQUIRED_TYPES <= pull_request_types(removed, with_paths=True))
                self.assertFalse(REQUIRED_TYPES <= pull_request_types(workflow))

    def test_text_edits_do_not_replace_pending_validations(self):
        for name in ("dependency-refresh", "linux-package-install"):
            with self.subTest(name=name):
                workflow = (WORKFLOW.parent / f"{name}.yml").read_text(encoding="utf-8")
                guard = "github.event.action == 'edited' && github.event.changes.base.ref == null"
                group = "  group: " + name + "-${{ " + guard + " && github.run_id || github.ref }}"
                self.assertIn(group, workflow.splitlines())

    def test_expensive_jobs_skip_text_edits_but_run_for_base_retargets(self):
        for path, job_names in FILTERED_JOBS.items():
            workflow = (ROOT / path).read_text(encoding="utf-8")
            for job_name in job_names:
                with self.subTest(path=path, job=job_name):
                    self.assertTrue(has_edited_base_filter(workflow, job_name))

    def test_missing_edited_or_implicit_defaults_do_not_satisfy_contract(self):
        for config in ("on:\n  pull_request:\n  push:\n",
                       "on:\n  pull_request:\n    types: [opened, synchronize, reopened]\n"):
            with self.subTest(config=config):
                self.assertFalse(REQUIRED_TYPES <= pull_request_types(config))

    def test_other_events_cannot_satisfy_pull_request_contract(self):
        config = "on:\n  pull_request:\n  other:\n    types: [opened, synchronize, reopened, edited]\n"
        self.assertFalse(REQUIRED_TYPES <= pull_request_types(config))

    def test_branch_or_path_filters_cannot_hide_house_rules(self):
        types = "    types: [opened, synchronize, reopened, edited]\n"
        for restriction in ("    branches: [main]\n",
                            "    branches-ignore: [main]\n",
                            "    paths: ['backend/**']\n",
                            "    paths-ignore: ['docs/**']\n"):
            for body in (types + restriction, restriction + types,
                         types + "\n    # still inside the event\n" + restriction):
                with self.subTest(body=body):
                    self.assertFalse(REQUIRED_TYPES <= pull_request_types(
                        "on:\n  pull_request:\n" + body + "  push:\n"))

    def test_duplicate_event_or_activity_key_is_rejected(self):
        header = "on:\n  pull_request:\n"
        types = "    types: [opened, synchronize, reopened, edited]\n"
        for config in (header + types + "    types: [opened]\n",
                       header + types + "  pull_request:\n    types: [opened]\n",
                       header + types + "on:\n  pull_request:\n    types: [opened]\n",
                       header + types + "\n  # duplicate event\n  pull_request:\n    types: [opened]\n"):
            with self.subTest(config=config):
                self.assertFalse(REQUIRED_TYPES <= pull_request_types(config))

    def test_unfiltered_extra_activity_is_allowed(self):
        config = "on:\n  pull_request:\n    types: [edited, opened, synchronize, reopened, ready_for_review]\n"
        self.assertTrue(REQUIRED_TYPES <= pull_request_types(config))
