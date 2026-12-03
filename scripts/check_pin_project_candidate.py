#!/usr/bin/env python3
"""Validate the isolated pin-project-lite resolution and strict audit delta."""

import argparse
import json
from pathlib import Path
import tomllib

from check_bincode_candidate import REGISTRY, packages, require_version, warnings

NAME = "pin-project-lite"
OLD = "0.2.18"
NEW = "0.2.19"
NEW_CHECKSUM = "f120c8d5021b34abd2f2ffd7ee96687cbcd6c54a3e68d86b6169f4a5cd480ffe"
YANKED = ("yanked", NAME, OLD, None)


def check_registry(entries):
    matches = [entry for entry in entries if entry.get("vers") == NEW]
    if len(matches) != 1:
        raise ValueError("Missing or duplicate candidate registry version")
    entry = matches[0]
    if (entry.get("name") != NAME or entry.get("yanked") is not False
            or entry.get("cksum") != NEW_CHECKSUM):
        raise ValueError("Candidate registry identity, availability or checksum mismatch")
    return {"package": NAME, "version": NEW, "yanked": False, "checksum": NEW_CHECKSUM}


def check_locks(before, after):
    old, new = packages(before), packages(after)
    require_version(old, NAME, OLD)
    require_version(new, NAME, NEW)
    previous = old.pop((NAME, OLD, REGISTRY))
    candidate = new.pop((NAME, NEW, REGISTRY))
    if candidate.get("checksum") != NEW_CHECKSUM or previous.get("checksum") == NEW_CHECKSUM:
        raise ValueError("Invalid candidate checksum")
    if candidate != dict(previous, version=NEW, checksum=NEW_CHECKSUM):
        raise ValueError("Unexpected pin-project-lite package record change")
    if old != new or ({k: v for k, v in before.items() if k != "package"}
                      != {k: v for k, v in after.items() if k != "package"}):
        raise ValueError("Unrelated lockfile change")
    return {"package": NAME, "before_version": OLD, "after_version": NEW}


def check_audits(before, after):
    old, new = warnings(before), warnings(after)
    if YANKED not in old or new != old - {YANKED}:
        raise ValueError("Expected removal of only the pin-project-lite yanked warning")
    return {"removed_warning": list(YANKED), "remaining_warning_count": len(new),
            "strict_audit_clean": not new}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("lock", "audit", "registry"))
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path, nargs="?")
    args = parser.parse_args()
    if args.kind == "registry":
        if args.after is not None:
            parser.error("registry accepts one index file")
        result = check_registry(json.loads(line) for line in
                                args.before.read_text(encoding="utf-8").splitlines() if line.strip())
    else:
        if args.after is None:
            parser.error("lock and audit require two files")
        load = tomllib.loads if args.kind == "lock" else json.loads
        compare = check_locks if args.kind == "lock" else check_audits
        result = compare(load(args.before.read_text(encoding="utf-8")),
                         load(args.after.read_text(encoding="utf-8")))
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
