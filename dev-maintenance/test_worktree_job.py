import os
from pathlib import Path
import sys
import signal
import tempfile
import unittest
from unittest.mock import patch

import worktree_job as m


class WorktreeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.pool = self.root / "pool"
        self.pool.mkdir()
        m.git(self.repo, "init", "-q")
        m.git(self.repo, "config", "user.name", "Test")
        m.git(self.repo, "config", "user.email", "test@example.invalid")
        m.git(self.repo, "config", "core.autocrlf", "false")
        (self.repo / ".gitignore").write_text("ignored\n")
        (self.repo / "tracked").write_text("original")
        m.git(self.repo, "add", ".")
        m.git(self.repo, "commit", "-qm", "initial")
        self.sha = m.git(self.repo, "rev-parse", "HEAD").decode().strip()

    def run_code(self, code):
        return m.run(self.repo, self.sha, [sys.executable, "-S", "-c", code], self.pool)

    def test_clean_success_and_failure(self):
        for code in (0, 7):
            self.assertEqual(self.run_code(f"raise SystemExit({code})"), code)
            self.assertEqual(list(self.pool.iterdir()), [])

    @unittest.skipUnless(os.name == "posix", "POSIX process signal return codes required")
    def test_signalled_child_retains_worktree(self):
        for sig in (signal.SIGTERM, signal.SIGKILL):
            with self.subTest(signal=sig):
                before = set(self.pool.glob("*/checkout"))
                code = f"import os; os.kill(os.getpid(), {int(sig)})"
                self.assertEqual(self.run_code(code), 128 + int(sig))
                retained = set(self.pool.glob("*/checkout")) - before
                self.assertEqual(len(retained), 1)
                self.assertEqual((retained.pop() / "tracked").read_text(), "original")

    def test_normal_signal_like_exit_codes_still_clean_up(self):
        for code in (130, 137, 143):
            with self.subTest(code=code):
                self.assertEqual(self.run_code(f"raise SystemExit({code})"), code)
                self.assertEqual(list(self.pool.iterdir()), [])

    def simulate_windows_exit(self, status):
        real_run = m.subprocess.run

        def dispatch(args, *pos, **kwargs):
            if args == ["fixture"]:
                return m.subprocess.CompletedProcess(args, status)
            return real_run(args, *pos, **kwargs)

        with patch.object(m.sys, "platform", "win32"), patch.object(m.subprocess, "run", side_effect=dispatch):
            return m.run(self.repo, self.sha, ["fixture"], self.pool)

    def test_windows_uncertain_exit_retains_worktree(self):
        for status in (0xC000013A, 0xC0000005, 0xC0000144, 0x80000003):
            with self.subTest(status=status):
                before = set(self.pool.glob("*/checkout"))
                self.assertEqual(self.simulate_windows_exit(status), status)
                retained = set(self.pool.glob("*/checkout")) - before
                self.assertEqual(len(retained), 1)
                self.assertEqual((retained.pop() / "tracked").read_text(), "original")

    def test_windows_normal_exit_still_cleans_worktree(self):
        for status in (0, 7, 130, 137, 143):
            with self.subTest(status=status):
                self.assertEqual(self.simulate_windows_exit(status), status)
                self.assertEqual(list(self.pool.iterdir()), [])

    def test_dirty_and_ignored_preserved(self):
        for name in ("untracked", "ignored", "tracked"):
            self.assertEqual(self.run_code(f"from pathlib import Path; Path({name!r}).write_text('keep')"), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 3)
        self.assertEqual((self.repo / "tracked").read_text(), "original")
        for name in ("untracked", "ignored", "tracked"):
            self.assertTrue(any((p / name).is_file() and (p / name).read_text() == "keep" for p in retained))

    def test_clean_filter_cannot_hide_modified_file_from_retention(self):
        # A real Git clean filter consumes the input but always emits the
        # committed bytes, making both status and non-forced removal unsafe.
        helper = self.root / "mask.py"
        marker = self.root / "clean-ran"
        helper.write_text("import sys\nfrom pathlib import Path\n"
                          f"Path({str(marker)!r}).write_bytes(b'called')\n"
                          "sys.stdin.buffer.read()\n"
                          "sys.stdout.buffer.write(b'original')\n", encoding="utf-8")
        executable = Path(sys.executable).as_posix()
        m.git(self.repo, "config", "filter.mask.clean", f'"{executable}" "{helper.as_posix()}"')
        (self.repo / ".gitattributes").write_bytes(b"tracked filter=mask\n")
        m.git(self.repo, "add", ".gitattributes", "tracked")
        m.git(self.repo, "commit", "-qm", "filter fixture")
        self.sha = m.git(self.repo, "rev-parse", "HEAD").decode().strip()
        marker.unlink(missing_ok=True)
        self.assertEqual(self.run_code("from pathlib import Path; Path('tracked').write_bytes(b'modified')"), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertEqual((retained[0] / "tracked").read_bytes(), b"modified")
        self.assertEqual((self.repo / "tracked").read_bytes(), b"original")
        self.assertFalse(marker.exists(), "checking for cleanup must not run the clean filter")

    def test_line_ending_change_cannot_be_removed_as_clean(self):
        (self.repo / ".gitattributes").write_bytes(b"endings.txt text eol=crlf\n")
        (self.repo / "endings.txt").write_bytes(b"first\nsecond\n")
        m.git(self.repo, "add", ".gitattributes", "endings.txt")
        m.git(self.repo, "commit", "-qm", "line ending fixture")
        self.sha = m.git(self.repo, "rev-parse", "HEAD").decode().strip()
        code = ("from pathlib import Path; p=Path('endings.txt'); "
                "assert p.read_bytes() == b'first\\r\\nsecond\\r\\n'; "
                "p.write_bytes(b'first\\nsecond\\n')")
        self.assertEqual(self.run_code(code), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertEqual((retained[0] / "endings.txt").read_bytes(), b"first\nsecond\n")

    def test_explicit_transformations_retain_even_clean_worktrees(self):
        for attribute in ("filter=unset", "filter=unspecified", "-filter", "ident",
                          "working-tree-encoding=UTF-8"):
            with self.subTest(attribute=attribute):
                (self.repo / ".gitattributes").write_bytes(f"tracked {attribute}\n".encode("ascii"))
                m.git(self.repo, "add", ".gitattributes")
                m.git(self.repo, "commit", "-qm", "attribute fixture")
                self.sha = m.git(self.repo, "rev-parse", "HEAD").decode().strip()
                before = set(self.pool.glob("*/checkout"))
                self.assertEqual(self.run_code("pass"), 1)
                self.assertEqual(len(set(self.pool.glob("*/checkout")) - before), 1)

    def test_clean_worktree_with_crlf_conversion_is_removed(self):
        (self.repo / ".gitattributes").write_bytes(b"endings.txt text eol=crlf\n")
        (self.repo / "endings.txt").write_bytes(b"first\nsecond\n")
        m.git(self.repo, "add", ".gitattributes", "endings.txt")
        m.git(self.repo, "commit", "-qm", "line ending fixture")
        self.sha = m.git(self.repo, "rev-parse", "HEAD").decode().strip()
        self.assertEqual(self.run_code("pass"), 0)
        self.assertEqual(list(self.pool.iterdir()), [])

    def test_staged_attributes_are_checked_when_worktree_attributes_are_absent(self):
        attributes = self.repo / ".gitattributes"
        attributes.write_bytes(b"")
        m.git(self.repo, "add", ".gitattributes")
        m.git(self.repo, "commit", "-qm", "attributes fixture")
        attributes.write_bytes(b"tracked filter=mask\n")
        m.git(self.repo, "add", ".gitattributes")
        attributes.write_bytes(b"")
        self.assertEqual(m.git(self.repo, "check-attr", "--all", "--", "tracked"), b"")
        self.assertIn(b"filter: mask", m.git(self.repo, "check-attr", "--cached", "--all", "--", "tracked"))
        self.assertFalse(m.ordinary_index_without_transforms(self.repo))

    def test_incomplete_attribute_inventory_retains_worktree(self):
        real_git = m.git

        def malformed(repo, *args, **kwargs):
            if args[0] == "check-attr":
                return b"tracked\0filter\0"
            return real_git(repo, *args, **kwargs)

        with patch.object(m, "git", side_effect=malformed):
            self.assertEqual(self.run_code("pass"), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertEqual((retained[0] / "tracked").read_bytes(), b"original")

    def test_index_flags_preserve_modified_files(self):
        for flag in ("assume-unchanged", "skip-worktree"):
            with self.subTest(flag=flag):
                code = (
                    "import subprocess; from pathlib import Path; "
                    f"subprocess.check_call(['git','update-index','--{flag}','tracked']); "
                    "Path('tracked').write_text('keep')"
                )
                before = set(self.pool.glob("*/checkout"))
                self.assertEqual(self.run_code(code), 1)
                retained = set(self.pool.glob("*/checkout")) - before
                self.assertEqual(len(retained), 1)
                self.assertEqual((retained.pop() / "tracked").read_text(), "keep")
        self.assertEqual((self.repo / "tracked").read_text(), "original")

    def test_index_flags_alone_require_retention(self):
        for flag in ("assume-unchanged", "skip-worktree"):
            with self.subTest(flag=flag):
                code = f"import subprocess; subprocess.check_call(['git','update-index','--{flag}','tracked'])"
                before = set(self.pool.glob("*/checkout"))
                self.assertEqual(self.run_code(code), 1)
                retained = set(self.pool.glob("*/checkout")) - before
                self.assertEqual(len(retained), 1)
                self.assertEqual((retained.pop() / "tracked").read_text(), "original")

    def test_relaxed_ctime_preserves_same_size_modified_file(self):
        m.git(self.repo, "config", "core.trustctime", "false")
        code = (
            "import os,subprocess; from pathlib import Path; "
            "p=Path('tracked'); os.utime(p,(1000000000,1000000000)); "
            "subprocess.check_call(['git','update-index','--refresh']); "
            "s=p.stat(); p.write_text('modified'); "
            "os.utime(p,ns=(s.st_atime_ns,s.st_mtime_ns))"
        )
        self.assertEqual(self.run_code(code), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertEqual((retained[0] / "tracked").read_text(), "modified")
        self.assertEqual((self.repo / "tracked").read_text(), "original")

    def test_relaxed_ctime_retains_clean_worktree(self):
        m.git(self.repo, "config", "core.trustctime", "no")
        self.assertEqual(self.run_code("raise SystemExit(7)"), 7)
        self.assertEqual(len(list(self.pool.glob("*/checkout"))), 1)

    def test_minimal_stat_checks_preserve_modified_content(self):
        m.git(self.repo, "config", "core.checkStat", "minimal")
        code = (
            "import os,subprocess; from pathlib import Path; "
            "p=Path('tracked'); os.utime(p,(1000000000,1000000000)); "
            "subprocess.check_call(['git','update-index','--refresh']); "
            "s=p.stat(); p.write_text('modified'); "
            "os.utime(p,ns=(s.st_atime_ns,s.st_mtime_ns))"
        )
        self.assertEqual(self.run_code(code), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertEqual((retained[0] / "tracked").read_text(), "modified")
        self.assertEqual((self.repo / "tracked").read_text(), "original")

    def test_minimal_stat_checks_retain_even_clean_worktrees(self):
        m.git(self.repo, "config", "core.checkStat", "minimal")
        for status in (0, 7):
            with self.subTest(status=status):
                before = set(self.pool.glob("*/checkout"))
                self.assertEqual(self.run_code(f"raise SystemExit({status})"), status or 1)
                retained = set(self.pool.glob("*/checkout")) - before
                self.assertEqual(len(retained), 1)

    @unittest.skipUnless(os.name == "posix", "POSIX executable bit required")
    def test_disabled_filemode_preserves_mode_only_change(self):
        m.git(self.repo, "config", "core.filemode", "false")
        self.assertEqual(self.run_code("from pathlib import Path; p=Path('tracked'); p.chmod(p.stat().st_mode | 0o100)"), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertTrue((retained[0] / "tracked").stat().st_mode & 0o100)
        self.assertEqual((retained[0] / "tracked").read_text(), "original")
        self.assertFalse((self.repo / "tracked").stat().st_mode & 0o100)

    def test_default_stat_checks_allow_clean_removal(self):
        m.git(self.repo, "config", "core.checkStat", "default")
        self.assertEqual(self.run_code("pass"), 0)
        self.assertEqual(list(self.pool.iterdir()), [])

    @unittest.skipUnless(os.name == "posix", "POSIX fsmonitor hook fixture required")
    def test_fsmonitor_hook_cannot_hide_modified_file_from_retention(self):
        hook = self.root / "monitor-hook"
        hook.write_text('#!/bin/sh\nprintf "token\\000"\n')
        hook.chmod(0o700)
        code = (
            "import subprocess; from pathlib import Path; "
            f"subprocess.check_call(['git','config','core.fsmonitor',{str(hook)!r}]); "
            "subprocess.check_call(['git','config','core.fsmonitorHookVersion','2']); "
            "subprocess.check_call(['git','status','--porcelain']); "
            "subprocess.check_call(['git','status','--porcelain']); "
            "Path('tracked').write_text('modified')"
        )
        self.assertEqual(self.run_code(code), 1)
        retained = list(self.pool.glob("*/checkout"))
        self.assertEqual(len(retained), 1)
        self.assertEqual((retained[0] / "tracked").read_text(), "modified")
        self.assertEqual((self.repo / "tracked").read_text(), "original")

    def test_enabled_fsmonitor_retains_even_clean_worktrees(self):
        for setting in ("true", " false "):
            with self.subTest(setting=setting):
                before = set(self.pool.glob("*/checkout"))
                code = (
                    "import subprocess; "
                    f"subprocess.check_call(['git','config','core.fsmonitor',{setting!r}]); "
                    "raise SystemExit(7)"
                )
                self.assertEqual(self.run_code(code), 7)
                self.assertEqual(len(set(self.pool.glob("*/checkout")) - before), 1)

    def test_disabled_fsmonitor_allows_clean_removal(self):
        m.git(self.repo, "config", "core.fsmonitor", "false")
        self.assertEqual(self.run_code("pass"), 0)
        self.assertEqual(list(self.pool.iterdir()), [])

    def test_explicit_trusted_ctime_allows_clean_removal(self):
        m.git(self.repo, "config", "core.trustctime", "true")
        self.assertEqual(self.run_code("pass"), 0)
        self.assertEqual(list(self.pool.iterdir()), [])

    def test_new_commit_preserved(self):
        code = "import subprocess; subprocess.check_call(['git','commit','--allow-empty','-qm','new'])"
        self.assertEqual(self.run_code(code), 1)
        worktree = next(self.pool.glob("*/checkout"))
        self.assertNotEqual(m.git(worktree, "rev-parse", "HEAD").decode().strip(), self.sha)

    def test_reset_commit_preserved(self):
        code = "import subprocess; subprocess.check_call(['git','commit','--allow-empty','-qm','new']); subprocess.check_call(['git','reset','--hard','HEAD~1'])"
        self.assertEqual(self.run_code(code), 1)
        self.assertEqual(len(list(self.pool.glob("*/checkout"))), 1)

    def test_invalid_ref_rejected(self):
        with self.assertRaises(ValueError):
            m.run(self.repo, "HEAD", [sys.executable], self.pool)
        self.assertEqual(list(self.pool.iterdir()), [])

    def test_failed_dispatch_preserves(self):
        with self.assertRaises(FileNotFoundError):
            m.run(self.repo, self.sha, [str(self.root / "missing")], self.pool)
        self.assertEqual(len(list(self.pool.glob("*/checkout"))), 1)

    def test_git_environment_isolation(self):
        with patch.dict(os.environ, {"GIT_DIR": str(self.root / "missing")}):
            self.assertEqual(self.run_code("pass"), 0)
        self.assertEqual(list(self.pool.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
