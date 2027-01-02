"""Read-only aggregate inventory of the bundled PID formula catalogue."""

import argparse
import hashlib
import json
import os
import re
import sqlite3
from contextlib import closing
from pathlib import Path


MAX_DATABASE_BYTES = 8 * 1024 * 1024
MAX_ROWS = 10000
MAX_FIELD_CHARS = 512
MAX_VM_STEPS = 2_000_000
ARITHMETIC = re.compile(r"[A-Ea-e0-9.+*/() -]+", re.ASCII)
MODE22 = re.compile(r"22[0-9A-Fa-f]{4}", re.ASCII)


def inventory(path):
    path = path.resolve(strict=True)
    if not path.is_file():
        raise ValueError("Expected a standalone SQLite file")
    with path.open("rb") as stream:
        limit = MAX_DATABASE_BYTES + 1
        # The descriptor size is an allocation hint, not an acceptance limit.
        # If the file grew, read the remaining bounded prefix before validation.
        try:
            hint = os.fstat(stream.fileno()).st_size
        except OSError:
            hint = MAX_DATABASE_BYTES
        first = min(limit, max(0, hint) + 1)
        snapshot = stream.read(first)
        if len(snapshot) == first < limit:
            snapshot += stream.read(limit - first)
    if not 0 < len(snapshot) <= MAX_DATABASE_BYTES:
        raise ValueError("Unexpected catalogue size")
    # Inspect exactly the bytes we hash. Never attach the original file or its journals.
    with closing(sqlite3.connect(":memory:")) as db:
        db.deserialize(snapshot)
        db.execute("PRAGMA trusted_schema = OFF")
        db.execute("PRAGMA query_only = ON")
        db.setlimit(sqlite3.SQLITE_LIMIT_LENGTH, MAX_DATABASE_BYTES)
        db.set_progress_handler(lambda: 1, MAX_VM_STEPS)
        if db.execute("PRAGMA quick_check(1)").fetchall() != [("ok",)]:
            raise ValueError("Catalogue integrity check failed")
        if db.execute(
            "SELECT type FROM pragma_table_list WHERE schema='main' AND name='vehicle_pids'"
        ).fetchall() != [("table",)]:
            raise ValueError("Expected a vehicle_pids table")
        count = 0
        pids, equations, units = {}, {}, {}
        for row in db.execute(
            "SELECT pid, equation, unit FROM main.vehicle_pids LIMIT ?", (MAX_ROWS + 1,)
        ):
            if count >= MAX_ROWS:
                raise ValueError("Too many catalogue rows")
            for value in row:
                if (
                    not isinstance(value, str)
                    or len(value) > MAX_FIELD_CHARS
                    or not value.strip()
                    or not value.isprintable()
                ):
                    raise ValueError("Empty or invalid catalogue field")
            pid, equation, unit = row
            count += 1
            pids[pid] = pids.get(pid, 0) + 1
            equations[equation] = equations.get(equation, 0) + 1
            units[unit] = units.get(unit, 0) + 1
    if not count:
        raise ValueError("Empty catalogue")
    return {
        "purpose": "Syntax and unit inventory only; not formula parity or OEM validation.",
        "sha256": hashlib.sha256(snapshot).hexdigest(),
        "rows": count,
        "distinct_pids": len(pids),
        "distinct_formulas": len(equations),
        "compact_mode22_rows": sum(n for pid, n in pids.items() if MODE22.fullmatch(pid)),
        "arithmetic_character_rows": sum(n for equation, n in equations.items() if ARITHMETIC.fullmatch(equation)),
        "unit_labels": dict(sorted(units.items())),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalogue", type=Path)
    args = parser.parse_args()
    try:
        result = inventory(args.catalogue)
    except (OSError, ValueError, sqlite3.Error):
        parser.error("Cannot audit catalogue. Check the file, schema and limits.")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
