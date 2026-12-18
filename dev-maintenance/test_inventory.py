import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import inventory as m


class InventoryTests(unittest.TestCase):
    def test_records_and_spaces(self):
        path = os.fsencode(os.path.abspath("checkout with spaces"))
        rows = m.parse_worktrees(b"worktree " + path + b"\0HEAD " + b"a" * 40 + b"\0branch refs/heads/main\0\0worktree " + path + b"-two\0HEAD " + b"b" * 64 + b"\0detached\0locked reason\0\0")
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[1]["flags"], ["detached", "locked"])
        self.assertEqual(rows[0]["path"], os.fsdecode(path))

    def test_invalid_records(self):
        for raw in (b"garbage\0\0", b"worktree relative\0\0", b"worktree /missing-terminator\0"):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                m.parse_worktrees(raw)

    def test_incomplete_or_contradictory_inventory_is_unavailable(self):
        path = b"worktree " + os.fsencode(os.path.abspath("checkout")) + b"\0"
        head = b"HEAD " + b"a" * 40 + b"\0"
        branch = b"branch refs/heads/main\0"
        valid = path + head + branch + b"\0"
        cases = (b"", b"\0\0", path + b"\0", path + branch + b"\0",
                 path + head + b"\0", path + head + branch + b"detached\0\0",
                 path + head + b"bare\0\0", path + b"HEAD abc\0" + branch + b"\0",
                 valid + valid, valid + b"\0", path + head + b"detached\0detached\0\0")
        for raw in cases:
            with self.subTest(raw=raw):
                with patch.object(m, "command", return_value={"status": "ok", "output": raw}):
                    result = m.worktree_inventory(".")
                self.assertEqual(result["status"], "unavailable")
                self.assertNotIn("worktrees", result)

    def test_real_bare_and_unborn_repositories(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = m.git_env()
            for bare in (False, True):
                with self.subTest(bare=bare):
                    root = Path(tmp) / ("bare" if bare else "unborn")
                    args = ["git", "init", "-q", "--object-format=sha1"]
                    if bare:
                        args.append("--bare")
                    subprocess.run([*args, str(root)], env=env, check=True, capture_output=True)
                    result = m.worktree_inventory(root)
                    self.assertEqual(result["status"], "ok")
                    self.assertEqual(len(result["worktrees"]), 1)
                    item = result["worktrees"][0]
                    if bare:
                        self.assertIn("bare", item["flags"])
                        self.assertNotIn("HEAD", item)
                    else:
                        self.assertEqual(item["HEAD"], "0" * 40)
                        self.assertTrue(item["branch"].startswith("refs/heads/"))

    def test_git_failure_not_empty_success(self):
        with patch.object(m, "command", return_value={"status": "unavailable"}):
            self.assertEqual(m.worktree_inventory(".")["status"], "unavailable")

    def test_real_git_worktree(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            root.mkdir()
            def git(*args):
                env = {k: v for k, v in os.environ.items() if not k.upper().startswith("GIT_")}
                subprocess.run(["git", *args], cwd=root, env=env, check=True, capture_output=True)
            git("init", "-q")
            git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--allow-empty", "-qm", "test")
            other = Path(tmp) / "other space"
            git("worktree", "add", "--detach", str(other))
            (other / "keep").write_text("preserve")
            result = m.worktree_inventory(root)
            self.assertEqual(result["status"], "ok")
            self.assertEqual(len(result["worktrees"]), 2)
            self.assertTrue(all(x["disposal"] == "not_authorized_by_inventory" for x in result["worktrees"]))
            self.assertEqual((other / "keep").read_text(), "preserve")

    def test_docker_read_only(self):
        with patch.object(m, "command", side_effect=[{"status": "ok", "output": b"desktop-linux\n"}, {"status": "ok", "output": b'{"Type":"Images","TotalCount":"2","Active":"1","Size":"2GB","Reclaimable":"1GB"}\n'}]) as call:
            result = m.docker_inventory(".")
        self.assertEqual(result["context"], "desktop-linux")
        self.assertEqual(result["disposal"], "not_authorized_by_inventory")
        self.assertEqual(call.call_args_list[1].args[0], ["docker", "system", "df", "--format", "{{json .}}"])

    def docker_rows(self, rows, context=b"default\n"):
        output = b"\n".join(json.dumps(row).encode("utf-8") for row in rows)
        with patch.object(m, "command", side_effect=[
            {"status": "ok", "output": context},
            {"status": "ok", "output": output},
        ]) as call:
            result = m.docker_inventory(".")
        self.assertTrue(all(c.args[0][0] == "docker" for c in call.call_args_list))
        return result

    @staticmethod
    def docker_row(kind):
        return {"Type": kind, "TotalCount": "0", "Active": "0",
                "Size": "0B", "Reclaimable": "0B"}

    def test_complete_docker_rows(self):
        rows = [self.docker_row(kind) for kind in
                ("Images", "Containers", "Local Volumes", "Build Cache")]
        self.assertEqual(self.docker_rows(rows)["rows"], rows)

    def test_incomplete_or_contradictory_docker_rows(self):
        row = self.docker_row("Images")
        cases = ({}, {"Type": "Images", "Size": "2GB"}, {**row, "Active": None},
                 {**row, "Size": " "}, {**row, "TotalCount": "-1"},
                 {**row, "Active": "1"})
        for case in cases:
            with self.subTest(case=case):
                self.assertEqual(self.docker_rows([case])["status"], "unavailable")

    def test_duplicate_docker_type(self):
        self.assertEqual(self.docker_rows([self.docker_row("Images")] * 2)["status"],
                         "unavailable")

    def test_invalid_docker_context(self):
        for context in (b"", b"first\nsecond\n"):
            with self.subTest(context=context):
                self.assertEqual(self.docker_rows([self.docker_row("Images")], context)["status"],
                                 "unavailable")

    def test_docker_future_type_and_fields_preserved(self):
        row = {**self.docker_row("Future type"), "Future": "value"}
        self.assertEqual(self.docker_rows([row])["rows"], [row])

    def test_empty_docker_inventory(self):
        self.assertEqual(self.docker_rows([])["status"], "unavailable")

    def test_invalid_docker_output(self):
        with patch.object(m, "command", side_effect=[{"status": "ok", "output": b"default\n"}, {"status": "ok", "output": b"invalid"}]):
            self.assertEqual(m.docker_inventory(".")["status"], "unavailable")

    def test_timeout_not_success(self):
        with patch.object(m.subprocess, "run", side_effect=subprocess.TimeoutExpired("git", 30)):
            self.assertEqual(m.command(["git"], ".")["status"], "unavailable")


if __name__ == "__main__":
    unittest.main()
