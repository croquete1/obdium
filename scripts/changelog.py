"""Generate a reviewable, Git-checked patch for bilingual release notes. No writes or network."""

import argparse
import difflib
import io
import re
import subprocess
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
    return data.decode("utf-8")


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
    raw_index = read_page("README.md")
    index = raw_index.replace("\r\n", "\n")
    if target.exists() or target.is_symlink() or f"({filename})" in index:
        raise ValueError("Version already recorded")
    marker = f"\n{VERSIONS}\n"
    if index.count(marker) != 1:
        raise ValueError("Expected one versions section")
    raw_source = read_page("unreleased.md")
    source = raw_source.replace("\r\n", "\n")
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
    release_patch = diff(filename, "", release)
    index_patch = diff("README.md", index, updated)
    source_patch = diff("unreleased.md", source, DRAFT)
    canonical = release_patch + index_patch + source_patch
    # Do not advertise a byte-preserving patch when the current Git policy
    # would rewrite significant Markdown whitespace during application.
    try:
        whitespace = subprocess.run(
            ["git", "config", "--get", "apply.whitespace"],
            capture_output=True, timeout=10,
        )
    except FileNotFoundError as exc:
        raise ValueError("Git is required to validate changelog patches") from exc
    except subprocess.TimeoutExpired as exc:
        raise ValueError("Git configuration check timed out") from exc
    if whitespace.returncode not in (0, 1):
        raise ValueError("Cannot determine Git whitespace policy")
    if whitespace.stdout.strip().lower() in (b"fix", b"strip"):
        raise ValueError("Git apply.whitespace would modify patch contents")

    def applicable(patch: str) -> bool:
        try:
            checked = subprocess.run(
                ["git", "apply", "--check", "--no-ignore-whitespace", "-"],
                input=patch.encode("utf-8"), capture_output=True, timeout=10,
            )
        except FileNotFoundError as exc:
            raise ValueError("Git is required to validate changelog patches") from exc
        except subprocess.TimeoutExpired as exc:
            raise ValueError("Git patch check timed out") from exc
        return checked.returncode == 0

    # Git may normalize CRLF differently for each file, depending on attributes
    # and core.autocrlf. Prefer the existing canonical patch when applicable.
    if applicable(canonical):
        return canonical

    index_patches = [index_patch]
    source_patches = [source_patch]
    if raw_index != index:
        # Keep the original marker and insert using its own line ending.
        def insert(match: re.Match[str]) -> str:
            ending = "\r\n" if match.group().endswith("\r\n") else "\n"
            return match.group() + link.replace("\n", ending) + ending

        raw_updated = re.sub(r"\r?\n" + re.escape(VERSIONS) + r"\r?\n",
                             insert, raw_index, count=1)
        index_patches.append(diff("README.md", raw_index, raw_updated))
    if raw_source != source:
        ending = "\r\n" if raw_source.split("\n", 1)[0].endswith("\r") else "\n"
        source_patches.append(diff("unreleased.md", raw_source, DRAFT.replace("\n", ending)))

    # At most three further alternatives. Check without applying the patch or
    # changing any Git settings, including a user's whitespace policy.
    for i, index_variant in enumerate(index_patches):
        for j, source_variant in enumerate(source_patches):
            if i or j:
                patch = release_patch + index_variant + source_variant
                if applicable(patch):
                    return patch
    raise ValueError("Git rejected the changelog patch; check line endings and Git configuration")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("day")
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(prepare(args.version, args.day).encode("utf-8"))
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
