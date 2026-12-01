"""Read-only aggregate inventory of the bundled PID formula catalogue."""

import argparse
import hashlib
import json
import re
import sqlite3
from collections import Counter
from contextlib import closing
from pathlib import Path


MAX_DATABASE_BYTES = 8 * 1024 * 1024
MAX_ROWS = 10000
ARITHMETIC = re.compile(r"[A-Ea-e0-9.+*/() -]+", re.ASCII)
MODE22 = re.compile(r"22[0-9A-Fa-f]{4}", re.ASCII)


def inventory(path):
    path = path.resolve(strict=True)
    if not 0 < path.stat().st_size <= MAX_DATABASE_BYTES:
        raise ValueError("Unexpected catalogue size")
    before = hashlib.sha256(path.read_bytes()).hexdigest()
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        if db.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
            raise ValueError("Catalogue integrity check failed")
        rows = db.execute(
            "SELECT pid, equation, unit FROM vehicle_pids LIMIT ?", (MAX_ROWS + 1,)
        ).fetchall()
    if not rows or len(rows) > MAX_ROWS:
        raise ValueError("Unexpected catalogue row count")
    if any(not isinstance(value, str) or not value.strip() for row in rows for value in row):
        raise ValueError("Empty or invalid catalogue field")
    pids, equations, units = zip(*rows)
    after = hashlib.sha256(path.read_bytes()).hexdigest()
    if before != after:
        raise ValueError("Catalogue changed during inspection")
    return {
        "purpose": "Syntax and unit inventory only; not formula parity or OEM validation.",
        "sha256": before,
        "rows": len(rows),
        "distinct_pids": len(set(pids)),
        "distinct_formulas": len(set(equations)),
        "compact_mode22_rows": sum(bool(MODE22.fullmatch(pid)) for pid in pids),
        "arithmetic_character_rows": sum(bool(ARITHMETIC.fullmatch(eq)) for eq in equations),
        "unit_labels": dict(sorted(Counter(units).items())),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalogue", type=Path)
    args = parser.parse_args()
    print(json.dumps(inventory(args.catalogue), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
