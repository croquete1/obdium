"""Read-only inventory of Git worktrees and optional Docker storage."""
import argparse
import json
import os
import re
from pathlib import Path
import shutil
import subprocess

from worktree_job import git_env


def command(args, cwd):
    env = git_env()
    env["GIT_OPTIONAL_LOCKS"] = "0"
    try:
        result = subprocess.run(args, cwd=cwd, env=env, capture_output=True,
                                timeout=30, check=False)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return {"status": "unavailable", "reason": str(exc)}
    if result.returncode:
        return {"status": "unavailable", "exit_code": result.returncode}
    return {"status": "ok", "output": result.stdout}


def parse_worktrees(raw):
    if not raw or not raw.endswith(b"\0\0"):
        raise ValueError("Incomplete worktree inventory")
    records = []
    paths = set()
    for record in raw[:-2].split(b"\0\0"):
        fields = record.split(b"\0")
        if not fields[0].startswith(b"worktree "):
            raise ValueError("Missing worktree identity")
        item = {"path": os.fsdecode(fields[0][9:]), "flags": []}
        if not item["path"] or not os.path.isabs(item["path"]):
            raise ValueError("Invalid worktree path")
        if item["path"] in paths:
            raise ValueError("Duplicate worktree path")
        paths.add(item["path"])
        for field in fields[1:]:
            if not field:
                raise ValueError("Empty worktree field")
            key, _, value = field.partition(b" ")
            if key in (b"HEAD", b"branch"):
                name = key.decode("ascii")
                if name in item or not value:
                    raise ValueError("Duplicate or missing worktree metadata")
                item[name] = os.fsdecode(value)
            elif key in (b"detached", b"bare", b"locked", b"prunable"):
                flag = key.decode("ascii")
                if flag in item["flags"]:
                    raise ValueError("Duplicate worktree flag")
                item["flags"].append(flag)
            else:
                item["flags"].append("unknown")
        flags = item["flags"]
        if "bare" in flags:
            if "HEAD" in item or "branch" in item or "detached" in flags:
                raise ValueError("Contradictory bare worktree metadata")
        elif (not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", item.get("HEAD", ""))
              or ("branch" in item) == ("detached" in flags)):
            raise ValueError("Incomplete or contradictory worktree metadata")
        records.append(item)
    return records


def worktree_inventory(repo):
    result = command(["git", "worktree", "list", "--porcelain", "-z"], repo)
    if result["status"] != "ok":
        return result
    try:
        items = parse_worktrees(result["output"])
    except ValueError as exc:
        return {"status": "unavailable", "reason": str(exc)}
    for item in items:
        # Never inspect another checkout's files, infer inactivity, or delete it.
        item["disposal"] = "not_authorized_by_inventory"
    return {"status": "ok", "worktrees": items}


def docker_inventory(repo):
    context = command(["docker", "context", "show"], repo)
    if context["status"] != "ok":
        return context
    result = command(["docker", "system", "df", "--format", "{{json .}}"], repo)
    if result["status"] != "ok":
        return result
    try:
        rows = [json.loads(line) for line in result["output"].decode("utf-8").splitlines() if line.strip()]
        if not rows or any(not isinstance(row, dict) for row in rows):
            raise ValueError("Unexpected Docker inventory")
        name = context["output"].decode("utf-8").strip()
        if not name or len(name.splitlines()) != 1:
            raise ValueError("Invalid Docker context name")
        required = ("Type", "TotalCount", "Active", "Size", "Reclaimable")
        types = set()
        for row in rows:
            if any(not isinstance(row.get(key), str) or not row[key].strip() for key in required):
                raise ValueError("Incomplete Docker inventory row")
            if row["Type"] in types:
                raise ValueError("Duplicate Docker inventory type")
            types.add(row["Type"])
            if not all(row[key].isascii() and row[key].isdecimal() for key in ("TotalCount", "Active")):
                raise ValueError("Invalid Docker inventory count")
            if int(row["Active"]) > int(row["TotalCount"]):
                raise ValueError("Contradictory Docker inventory count")
    except (UnicodeError, ValueError) as exc:
        return {"status": "unavailable", "reason": str(exc)}
    return {"status": "ok", "context": name, "rows": rows,
            "disposal": "not_authorized_by_inventory"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--docker", action="store_true", help="Query the configured Docker context (read-only)")
    args = parser.parse_args()
    repo = Path(__file__).resolve().parent.parent
    report = {"checkout": str(repo), "free_bytes": shutil.disk_usage(repo).free,
              "logical_cpus": os.cpu_count(), "worktrees": worktree_inventory(repo)}
    if args.docker:
        report["docker"] = docker_inventory(repo)
    print(json.dumps(report, indent=2, ensure_ascii=True))
    return int(any(report[key]["status"] != "ok" for key in ("worktrees", "docker") if key in report))


if __name__ == "__main__":
    raise SystemExit(main())
