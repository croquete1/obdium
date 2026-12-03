#!/usr/bin/env python3
"""Check the isolated typed-index-collections 3.2.3 resolution experiment."""

import argparse
import json
from pathlib import Path
import tomllib

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
COLLECTIONS = "typed-index-collections"
REMOVED = {"bincode", "unty"}
BINC_WARN = ("unmaintained", "bincode", "2.0.1", "RUSTSEC-2025-0141")


def packages(lock):
    result = {}
    for package in lock["package"]:
        key = (package["name"], package["version"], package.get("source"))
        if key in result:
            raise ValueError(f"Duplicate package identity: {key}")
        result[key] = package
    return result


def require_version(items, name, version):
    if [key for key in items if key[0] == name] != [(name, version, REGISTRY)]:
        raise ValueError(f"Expected exactly one registry {name}@{version}")


def check_locks(before, after):
    old, new = packages(before), packages(after)
    require_version(old, COLLECTIONS, "3.5.0")
    require_version(new, COLLECTIONS, "3.2.3")
    require_version(old, "bincode", "2.0.1")
    require_version(old, "unty", "0.0.4")
    if any(key[0] in REMOVED for key in new):
        raise ValueError("Candidate still resolves bincode or unty")
    excluded = REMOVED | {COLLECTIONS}
    # Cargo 1.100.0 reselected one already locked syn version for bindgen.
    # Allow only the exact observed edge, with both syn records unchanged.
    # bindgen 0.73.2 declares syn >=2, <4; no package/version/checksum drift.
    bindgen = ("bindgen", "0.73.2", REGISTRY)
    bindgen_changed = old.get(bindgen) != new.get(bindgen)
    if bindgen_changed:
        previous = old.get(bindgen, {})
        deps = previous.get("dependencies", [])
        syn_keys = [("syn", version, REGISTRY) for version in ("3.0.10", "2.0.119")]
        if (deps.count("syn 3.0.10") != 1 or "syn 2.0.119" in deps
                or any(key not in old or old[key] != new.get(key) for key in syn_keys)):
            raise ValueError("Unexpected bindgen/syn resolution")
        expected = dict(previous, dependencies=[
            "syn 2.0.119" if dep == "syn 3.0.10" else dep for dep in deps])
        if new.get(bindgen) != expected:
            raise ValueError("Unexpected bindgen package change")
    old_remaining = {key: value for key, value in old.items() if key[0] not in excluded}
    new_remaining = {key: value for key, value in new.items() if key[0] not in excluded}
    if bindgen_changed:
        old_remaining[bindgen] = new[bindgen]
    if old_remaining != new_remaining:
        raise ValueError("Unrelated package resolution or dependency records changed")
    return {"removed": sorted(REMOVED), "changed": COLLECTIONS,
            "before_version": "3.5.0", "after_version": "3.2.3",
            "bindgen_syn_edge_changed": bindgen_changed}


def warnings(report):
    count = report["vulnerabilities"]["count"]
    if type(count) is not int or count != 0:
        raise ValueError("Experiment requires zero reported vulnerabilities")
    categories = report["warnings"]
    if not isinstance(categories, dict):
        raise ValueError("Invalid warnings object")
    result = set()
    for category, entries in categories.items():
        if not isinstance(category, str) or not isinstance(entries, list):
            raise ValueError("Invalid warning category")
        for entry in entries:
            package, advisory = entry["package"], entry.get("advisory")
            key = (category, package["name"], package["version"],
                   advisory["id"] if advisory is not None else None)
            if key in result:
                raise ValueError("Duplicate warning identity")
            result.add(key)
    return result


def check_audits(before, after):
    old, new = warnings(before), warnings(after)
    if BINC_WARN not in old or new != old - {BINC_WARN}:
        raise ValueError("Expected removal of only the bincode advisory")
    return {"removed_advisory": BINC_WARN[-1], "remaining_warning_count": len(new),
            "strict_audit_clean": not new}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("lock", "audit"))
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    if args.kind == "lock":
        result = check_locks(tomllib.loads(args.before.read_text(encoding="utf-8")),
                             tomllib.loads(args.after.read_text(encoding="utf-8")))
    else:
        result = check_audits(json.loads(args.before.read_text(encoding="utf-8")),
                              json.loads(args.after.read_text(encoding="utf-8")))
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
