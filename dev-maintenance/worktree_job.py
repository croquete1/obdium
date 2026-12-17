"""Run a foreground task in an isolated, disposable Git worktree."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def git_env():
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("GIT_")}
    env["GIT_NO_REPLACE_OBJECTS"] = "1"
    return env


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], env=git_env(),
                          check=True, stdout=subprocess.PIPE).stdout


def run(repo, commit, command, parent=None):
    if not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", commit) or not command:
        raise ValueError("An exact commit SHA and foreground command are required")
    if git(repo, "rev-parse", "--verify", commit + "^{commit}").strip() != commit.encode("ascii"):
        raise ValueError("Object is not the exact commit")
    directory = Path(tempfile.mkdtemp(prefix="dev-worktree-", dir=parent))
    worktree = directory / "checkout"
    try:
        git(repo, "worktree", "add", "--detach", str(worktree), commit)
        result = subprocess.run(command, cwd=worktree, env=git_env(), check=False)
        # A signalled child may not have completed its foreground cleanup.
        # Preserve its checkout before querying or removing anything else.
        if os.name == "posix" and result.returncode < 0:
            print(f"Retained interrupted worktree: {worktree}", file=sys.stderr)
            return 128 - result.returncode
        if sys.platform == "win32" and 0x80000000 <= result.returncode <= 0xFFFFFFFF:
            print(f"Retained uncertain Windows worktree: {worktree}", file=sys.stderr)
            return result.returncode
        # With ctime checks disabled, a same-size modification with an
        # unchanged mtime can evade both status and non-forced removal.
        if git(worktree, "config", "--type=bool", "--default=true", "--get",
               "core.trustctime").strip() != b"true":
            print(f"Retained worktree (ctime checks disabled): {worktree}", file=sys.stderr)
            return result.returncode or 1
        # Minimal stat checks ignore subsecond timestamps, permitting a
        # same-size rewrite within a second to escape the index checks.
        if git(worktree, "config", "--default=default", "--get",
               "core.checkStat").strip().lower() != b"default":
            print(f"Retained worktree (relaxed stat checks): {worktree}", file=sys.stderr)
            return result.returncode or 1
        # On POSIX, the executable bit is user data. Windows normally
        # disables Git filemode checks because its filesystem model differs.
        if os.name == "posix" and git(worktree, "config", "--type=bool",
                                       "--default=true", "--get", "core.filemode").strip() != b"true":
            print(f"Retained worktree (filemode checks disabled): {worktree}", file=sys.stderr)
            return result.returncode or 1
        # A filesystem monitor can mark changed entries as clean if its
        # event stream is incomplete. Do not trust it to certify deletion.
        if git(worktree, "config", "--null", "--default=false", "--get",
               "core.fsmonitor").lower() != b"false\0":
            print(f"Retained worktree (filesystem monitor configured): {worktree}", file=sys.stderr)
            return result.returncode or 1
        head = git(worktree, "rev-parse", "HEAD").strip()
        branch = git(worktree, "rev-parse", "--abbrev-ref", "HEAD").strip()
        changes = git(worktree, "status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored", "--ignore-submodules=none")
        history = git(worktree, "reflog", "show", "--format=%H", "HEAD").splitlines()
        # Status and non-forced worktree removal can both ignore modifications
        # hidden by assume-unchanged or skip-worktree. Retain any checkout
        # whose index cannot certify ordinary tracked entries.
        index_entries = git(worktree, "ls-files", "-v", "-z").split(b"\0")
        uncertain_index = any(not entry.startswith(b"H ") for entry in index_entries if entry)
        if (head != commit.encode("ascii") or branch != b"HEAD" or changes
                or history != [head] or uncertain_index):
            print(f"Retained worktree: {worktree}", file=sys.stderr)
            return result.returncode or 1
        git(repo, "worktree", "remove", str(worktree))
        directory.rmdir()
        return result.returncode
    except BaseException:
        print(f"Inspect retained worktree directory: {directory}", file=sys.stderr)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("commit")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command
    if command[:1] == ["--"]:
        command = command[1:]
    try:
        return run(Path(__file__).resolve().parent.parent, args.commit, command)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        print(str(exc), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
