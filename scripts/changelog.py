"""Generate a reviewable Git patch for bilingual release notes. No writes or network."""

import argparse
import difflib
import io
import re
import sys
from datetime import date
from pathlib import Path

DIRECTORY = Path("changelog")
LIMIT = 1024 * 1024
VERSIONS = "## Versões · Versions"
DRAFT = """# Por publicar · Unreleased

[Histórico · Changelog](README.md) · [English](#english)

## Português

## English
"""


def read_page(name: str) -> str:
    path = DIRECTORY / name
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Expected a regular file: {path}")
    with path.open("rb") as source:
        data = source.read(LIMIT + 1)
    if len(data) > LIMIT or not data.endswith(b"\n") or b"\0" in data:
        raise ValueError(f"Invalid Markdown input: {path}")
    return data.decode("utf-8").replace("\r\n", "\n")


def diff(name: str, old: str, new: str) -> str:
    path = f"changelog/{name}"
    # Git patches use LF-delimited lines, not every Unicode line separator.
    return "".join(difflib.unified_diff(
        io.StringIO(old, newline="\n").readlines(), io.StringIO(new, newline="\n").readlines(),
        f"a/{path}" if old else "/dev/null", f"b/{path}",
    ))


def prepare(version: str, day: str) -> str:
    if not re.fullmatch(r"(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}", version):
        raise ValueError("Expected a numeric MAJOR.MINOR.PATCH version")
    if date.fromisoformat(day).isoformat() != day:
        raise ValueError("Expected YYYY-MM-DD")
    if DIRECTORY.is_symlink() or DIRECTORY.resolve() != Path.cwd() / DIRECTORY:
        raise ValueError("Use the repository changelog directory")
    filename = version + ".md"
    target = DIRECTORY / filename
    index = read_page("README.md")
    if target.exists() or target.is_symlink() or f"({filename})" in index:
        raise ValueError("Version already recorded")
    marker = f"\n{VERSIONS}\n"
    if index.count(marker) != 1:
        raise ValueError("Expected one versions section")
    source = read_page("unreleased.md")
    if not source.startswith("# ") or source.count("\n## Português\n") != 1:
        raise ValueError("Missing or repeated Portuguese section")
    body = source.split("\n", 1)[1]
    if body.count("\n## English\n") != 1:
        raise ValueError("Missing or repeated English section")
    pt, en = body.split("\n## English\n")
    if not all(re.search(r"^- \S", section, re.MULTILINE)
               for section in (pt.partition("## Português\n")[2], en)):
        raise ValueError("Add entries in both languages first")
    release = f"# OBDium {version} · {day}\n" + body
    link = f"\n- [{version}]({filename}) · {day} · [Release](https://github.com/croquete1/obdium/releases/tag/v{version})"
    updated = index.replace(marker, marker + link + "\n")
    return (diff(filename, "", release) + diff("README.md", index, updated)
            + diff("unreleased.md", source, DRAFT))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("day")
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(prepare(args.version, args.day).encode("utf-8"))
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
