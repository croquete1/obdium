"""Inventory locked Cargo packages for review, not a licence verdict."""

import argparse
import json
import tomllib
from collections import Counter
from pathlib import Path


def package_key(package):
    name, version = package["name"], package["version"]
    source = package.get("source") or ""
    if not all(isinstance(value, str) for value in (name, version, source)):
        raise ValueError("Invalid package identity")
    if not name or not version:
        raise ValueError("Empty package identity")
    return name, version, source


def inventory(metadata, lock):
    if metadata.get("version") != 1 or not metadata.get("resolve"):
        raise ValueError("Full Cargo metadata format version 1 is required")
    locked = {}
    for package in lock["package"]:
        key = package_key(package)
        if key in locked:
            raise ValueError("Duplicate lock package identity")
        locked[key] = package
    if not locked:
        raise ValueError("Empty Cargo.lock inventory")

    packages = {}
    ids = {}
    for package in metadata["packages"]:
        key = package_key(package)
        if key not in locked or key in packages or package["id"] in ids:
            raise ValueError("Metadata package does not uniquely match Cargo.lock")
        packages[key] = package
        ids[package["id"]] = key

    resolved = set()
    for node in metadata["resolve"]["nodes"]:
        if node["id"] not in ids or ids[node["id"]] in resolved:
            raise ValueError("Invalid resolved package identity")
        resolved.add(ids[node["id"]])
    if not resolved:
        raise ValueError("Empty dependency resolution")

    rows = []
    for name, version, source in sorted(locked):
        key = name, version, source
        package = packages.get(key, {})
        expression = package.get("license") or None
        if expression is not None and not isinstance(expression, str):
            raise ValueError("Invalid licence declaration")
        expression = expression.strip() or None if expression else None
        rows.append({
            "name": name,
            "version": version,
            "source": source or None,
            "checksum": locked[key].get("checksum"),
            "coverage": "resolved" if key in resolved else (
                "metadata-only" if key in packages else "lock-only"
            ),
            "license": expression,
            "license_file_declared": bool(package.get("license_file")),
        })
    return {
        "purpose": "Inventory only; compatibility and distribution review required.",
        "locked_packages": len(rows),
        "coverage": dict(Counter(row["coverage"] for row in rows)),
        "declared_expressions": dict(Counter(row["license"] for row in rows if row["license"])),
        "without_expression": sum(row["license"] is None for row in rows),
        "license_file_declarations": sum(row["license_file_declared"] for row in rows),
        "packages": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("metadata", type=Path)
    parser.add_argument("lock", type=Path)
    args = parser.parse_args()
    report = inventory(json.loads(args.metadata.read_text(encoding="utf-8")),
                       tomllib.loads(args.lock.read_text(encoding="utf-8")))
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
