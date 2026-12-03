#!/usr/bin/env python3
"""Summarize cargo-audit evidence without changing the audit's exit policy."""

import json
import sys


def summarize(report):
    vulnerabilities = report["vulnerabilities"]["count"]
    if type(vulnerabilities) is not int or vulnerabilities < 0:
        raise ValueError("Invalid vulnerability count")
    warnings = report["warnings"]
    if not isinstance(warnings, dict):
        raise ValueError("Invalid warning categories")
    findings = []
    for category, entries in sorted(warnings.items()):
        if not isinstance(category, str) or not isinstance(entries, list):
            raise ValueError("Invalid warning category")
        for entry in entries:
            package = entry["package"]
            advisory = entry.get("advisory")
            name, version = package["name"], package["version"]
            advisory_id = advisory["id"] if advisory is not None else None
            if not all(isinstance(value, str) and value for value in (name, version)):
                raise ValueError("Invalid warning package identity")
            if advisory_id is not None and (not isinstance(advisory_id, str) or not advisory_id):
                raise ValueError("Invalid advisory identity")
            findings.append({"category": category, "name": name, "version": version,
                             "advisory": advisory_id})
    findings.sort(key=lambda item: (item["category"], item["name"], item["version"],
                                    item["advisory"] or ""))
    return {"vulnerability_count": vulnerabilities, "warning_count": len(findings),
            "warnings": findings}


def main():
    with open(sys.argv[1], encoding="utf-8") as source:
        report = json.load(source)
    print(json.dumps(summarize(report), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
