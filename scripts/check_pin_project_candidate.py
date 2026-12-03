#!/usr/bin/env python3
"""Validate the isolated pin-project-lite resolution and strict audit delta."""

import argparse
import json
from pathlib import Path
import re
import tomllib

from check_bincode_candidate import REGISTRY, packages, require_version, warnings

NAME = "pin-project-lite"
OLD = "0.2.18"
NEW = "0.2.17"
YANKED = ("yanked", NAME, OLD, None)


def check_locks(before, after):
    old, new = packages(before), packages(after)
    require_version(old, NAME, OLD)
    require_version(new, NAME, NEW)
    previous = old.pop((NAME, OLD, REGISTRY))
    candidate = new.pop((NAME, NEW, REGISTRY))
    checksum = candidate.get("checksum", "")
    if (not isinstance(checksum, str) or not re.fullmatch(r"[0-9a-f]{64}", checksum)
            or checksum == previous.get("checksum")):
        raise ValueError("Invalid candidate checksum")
    if candidate != dict(previous, version=NEW, checksum=checksum):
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
    parser.add_argument("kind", choices=("lock", "audit"))
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    load = tomllib.loads if args.kind == "lock" else json.loads
    compare = check_locks if args.kind == "lock" else check_audits
    print(json.dumps(compare(load(args.before.read_text(encoding="utf-8")),
                             load(args.after.read_text(encoding="utf-8"))), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
