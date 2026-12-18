"""Fail-closed tests for the manually authorized release target."""
import importlib.util
import json
import subprocess
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock
from urllib.parse import urlsplit


SCRIPT = Path(__file__).resolve().parents[1] / "ci" / "release-target.py"
SPEC = importlib.util.spec_from_file_location("release_target", SCRIPT)
release_target = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release_target)


class FakeResponse:
    def __init__(self, value):
        self.status = 200
        self.payload = json.dumps(value).encode("utf-8")

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return None

    def read(self, _limit):
        return self.payload


class ReleaseTargetTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        self.git("config", "user.name", "CI fixture")
        self.git("config", "user.email", "ci@example.invalid")
        (self.root / "source.txt").write_text("release source\n", encoding="utf-8")
        self.git("add", "source.txt")
        self.git("commit", "-qm", "release source")
        self.git("tag", "-a", "v1.2.3", "-m", "release v1.2.3")
        self.sha = self.git("rev-parse", "HEAD").strip()
        self.tag_object_sha = self.git("rev-parse", "refs/tags/v1.2.3").strip()
        self.tag_type = "tag"
        self.remote_sha = self.sha
        self.release_exists = False
        self.ruleset = {
            "id": 7,
            "target": "tag",
            "enforcement": "active",
            "conditions": {
                "ref_name": {"include": ["refs/tags/v*"], "exclude": []}
            },
            "rules": [{"type": "update"}, {"type": "deletion"}],
        }
        self.rule_summaries = None
        self.fail_resource = None
        self.calls = []

    def git(self, *args):
        return subprocess.check_output(["git", "-C", str(self.root), *args], text=True)

    def mock_api(self, request, timeout):
        self.assertEqual(timeout, release_target.API_TIMEOUT_SECONDS)
        path = urlsplit(request.full_url).path
        self.calls.append(path)
        if path == "/repos/croquete1/obdium/rulesets":
            self.assertIsNone(request.get_header("Authorization"))
            if self.fail_resource == "rulesets":
                raise urllib.error.HTTPError(request.full_url, 503, "Unavailable", {}, None)
            value = self.rule_summaries
            if value is None:
                value = ([{"id": 7, "target": "tag", "enforcement": "active"}]
                         if self.ruleset is not None else [])
        elif path == "/repos/croquete1/obdium/rulesets/7":
            value = self.ruleset
        elif path.startswith("/repos/croquete1/obdium/rulesets/"):
            self.fail(f"Unexpected ruleset request: {path}")
        elif path == "/repos/croquete1/obdium/git/ref/tags/v1.2.3":
            object_sha = self.tag_object_sha if self.tag_type == "tag" else self.sha
            value = {"object": {"sha": object_sha, "type": self.tag_type}}
        elif path == f"/repos/croquete1/obdium/git/tags/{self.tag_object_sha}":
            value = {"object": {"sha": self.remote_sha, "type": "commit"}}
        elif path == "/repos/croquete1/obdium/releases/tags/v1.2.3":
            if self.fail_resource == "release":
                raise urllib.error.HTTPError(request.full_url, 503, "Unavailable", {}, None)
            if self.release_exists:
                value = {"id": 123}
            else:
                raise urllib.error.HTTPError(request.full_url, 404, "Not Found", {}, None)
        else:
            if self.fail_resource == "tag":
                raise urllib.error.HTTPError(request.full_url, 503, "Unavailable", {}, None)
            self.fail(f"Unexpected API request: {path}")
        return FakeResponse(value)

    def validate(self, **overrides):
        values = {
            "tag": "v1.2.3",
            "sha": self.sha,
            "repository": "croquete1/obdium",
            "ref": "refs/tags/v1.2.3",
            "ref_name": "v1.2.3",
            "ref_type": "tag",
            "ref_protected": "true",
            "workspace": self.root,
            "token": "test-token",
        }
        values.update(overrides)
        return release_target.validate_release_target(**values)

    def test_protected_annotated_tag_and_no_release_pass(self):
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            self.validate()
        self.assertEqual(len(self.calls), 5)

    def test_protected_lightweight_tag_and_no_release_pass(self):
        self.git("tag", "--delete", "v1.2.3")
        self.git("tag", "v1.2.3")
        self.tag_type = "commit"
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            self.validate()
        self.assertEqual(len(self.calls), 4)

    def test_unprotected_tag_fails_before_network(self):
        with mock.patch.object(release_target.urllib.request, "urlopen") as urlopen:
            with self.assertRaisesRegex(ValueError, "not protected"):
                self.validate(ref_protected="false")
        urlopen.assert_not_called()

    def test_dispatch_must_target_exact_version_tag(self):
        for overrides in (
            {"ref_type": "branch"},
            {"ref": "refs/tags/v1.2.4", "ref_name": "v1.2.4"},
            {"tag": "release"},
            {"tag": "v01.2.3"},
            {"tag": "v1.2.3-beta"},
        ):
            with self.subTest(overrides=overrides):
                with self.assertRaises(ValueError):
                    self.validate(**overrides)

    def test_checked_out_tag_must_match_source_sha(self):
        with self.assertRaisesRegex(ValueError, "Checked-out tag"):
            with mock.patch.object(release_target.urllib.request, "urlopen") as urlopen:
                self.validate(sha="0" * 40)
        urlopen.assert_not_called()

    def test_remote_tag_must_match_source_sha(self):
        self.remote_sha = "0" * 40
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            with self.assertRaisesRegex(ValueError, "Remote release tag"):
                self.validate()
        self.assertNotIn("/releases/tags/v1.2.3", self.calls)

    def test_missing_remote_tag_fails_closed(self):
        def missing_tag(request, timeout):
            raise urllib.error.HTTPError(request.full_url, 404, "Not Found", {}, None)

        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=missing_tag):
            with self.assertRaisesRegex(ValueError, "status 404"):
                self.validate()

    def test_existing_release_is_rejected(self):
        self.release_exists = True
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            with self.assertRaisesRegex(ValueError, "already exists"):
                self.validate()

    def test_release_api_failure_does_not_mean_release_is_absent(self):
        self.fail_resource = "release"
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            with self.assertRaisesRegex(ValueError, "status 503"):
                self.validate()

    def test_release_requires_active_update_and_deletion_rules(self):
        invalid_rulesets = (
            None,
            {**self.ruleset, "enforcement": "evaluate"},
            {**self.ruleset, "id": 8},
            {
                **self.ruleset,
                "conditions": {
                    "ref_name": {"include": ["refs/tags/v*"], "exclude": ["refs/tags/v1.*"]}
                },
            },
            {**self.ruleset, "rules": [{"type": "deletion"}]},
        )
        for ruleset in invalid_rulesets:
            with self.subTest(ruleset=ruleset):
                self.ruleset = ruleset
                self.calls.clear()
                with mock.patch.object(
                    release_target.urllib.request, "urlopen", side_effect=self.mock_api
                ):
                    with self.assertRaisesRegex(ValueError, "No active refs/tags/v\\*"):
                        self.validate()
                self.assertNotIn(
                    "/repos/croquete1/obdium/git/ref/tags/v1.2.3", self.calls
                )

    def test_ruleset_api_failure_fails_closed(self):
        self.fail_resource = "rulesets"
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            with self.assertRaisesRegex(ValueError, "status 503"):
                self.validate()

    def test_ruleset_response_limit_fails_closed(self):
        summary = {"id": 7, "target": "tag", "enforcement": "active"}
        self.rule_summaries = [summary] * release_target.MAX_RULESETS_PER_REQUEST
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            with self.assertRaisesRegex(ValueError, "Too many tag rulesets"):
                self.validate()

    def test_active_ruleset_detail_limit_fails_closed(self):
        self.rule_summaries = [
            {"id": index + 1, "target": "tag", "enforcement": "active"}
            for index in range(release_target.MAX_RULESET_DETAILS + 1)
        ]
        with mock.patch.object(release_target.urllib.request, "urlopen", side_effect=self.mock_api):
            with self.assertRaisesRegex(ValueError, "Too many active tag rulesets"):
                self.validate()
        self.assertEqual(len(self.calls), 1)


if __name__ == "__main__":
    unittest.main()
