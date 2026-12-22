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


def git(repo, *args, input=None):
    return subprocess.run(["git", "-C", str(repo), *args], env=git_env(),
                          input=input, check=True, stdout=subprocess.PIPE).stdout


def ordinary_index_without_transforms(worktree):
    """Reject index flags or explicit conversions before asking Git for status."""
    raw = git(worktree, "ls-files", "-v", "-z")
    if raw and not raw.endswith(b"\0"):
        return False
    entries = raw[:-1].split(b"\0") if raw else []
    paths = []
    for entry in entries:
        if not entry.startswith(b"H ") or len(entry) <= 2:
            return False
        paths.append(entry[2:])
    tracked = set(paths)
    if len(tracked) != len(paths):
        return False
    if not paths:
        return True
    payload = b"\0".join(paths) + b"\0"
    dangerous = {b"filter", b"ident", b"working-tree-encoding"}
    for options in ((), ("--cached",)):
        attributes = git(worktree, "check-attr", *options, "--all", "-z", "--stdin", input=payload)
        if not attributes:
            continue
        parts = attributes.split(b"\0")
        if parts[-1] != b"" or (len(parts) - 1) % 3:
            return False
        seen = set()
        for path, attribute, _value in zip(parts[0:-1:3], parts[1:-1:3], parts[2:-1:3]):
            if path not in tracked or not attribute or (path, attribute) in seen:
                return False
            seen.add((path, attribute))
            if attribute in dangerous:
                return False
    return True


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
        # A Git clean filter can make modified bytes appear identical to the
        # index. Check both worktree and index attributes before status runs.
        if not ordinary_index_without_transforms(worktree):
            print(f"Retained worktree (index flags or content transforms): {worktree}", file=sys.stderr)
            return result.returncode or 1
        head = git(worktree, "rev-parse", "HEAD").strip()
        branch = git(worktree, "rev-parse", "--abbrev-ref", "HEAD").strip()
        changes = git(worktree, "status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored", "--ignore-submodules=none")
        history = git(worktree, "reflog", "show", "--format=%H", "HEAD").splitlines()
        if head != commit.encode("ascii") or branch != b"HEAD" or changes or history != [head]:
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
