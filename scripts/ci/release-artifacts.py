"""Stage the expected Tauri installers and verify their transfer before release.

Hashes verify transport integrity, not publisher authenticity or signing.
The release workflow still requires separate maintainer authorization.
"""
import argparse
import hashlib
import json
import re
import shutil
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path


FORMATS = {
    "linux": {"deb": ".deb", "rpm": ".rpm", "appimage": ".AppImage"},
    "windows": {"msi": ".msi", "nsis": ".exe"},
}
SAFE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]{0,199}")
SHA = re.compile(r"[0-9a-f]{40}")
CHECKSUM = re.compile(r"[0-9a-f]{64}")
# At most three records with names of at most 200 ASCII characters.
# This generous ceiling bounds memory before parsing untrusted transfer data.
MAX_MANIFEST_BYTES = 16 * 1024
MAX_MANIFEST_DEPTH = 8


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique_json_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"Duplicate manifest key: {key}")
        result[key] = value
    return result


def reject_json_constant(value):
    raise ValueError(f"Invalid JSON constant: {value}")


def read_manifest(path):
    require(path.is_file() and not path.is_symlink(), "Missing or invalid manifest")
    with path.open("rb") as stream:
        raw = stream.read(MAX_MANIFEST_BYTES + 1)
    require(0 < len(raw) <= MAX_MANIFEST_BYTES, "Invalid manifest byte length")
    try:
        data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_json_object,
                          parse_constant=reject_json_constant)
    except RecursionError as error:
        raise ValueError("Manifest nesting exceeds limit") from error
    # Use an iterative walk, independent of Python's recursion limit.
    pending = [(data, 0)]
    while pending:
        value, depth = pending.pop()
        require(depth <= MAX_MANIFEST_DEPTH, "Manifest nesting exceeds limit")
        if isinstance(value, dict):
            pending.extend((child, depth + 1) for child in value.values())
        elif isinstance(value, list):
            pending.extend((child, depth + 1) for child in value)
    return data, raw


def digest(path):
    require(path.is_file() and not path.is_symlink(), f"Not a regular installer: {path}")
    require(path.stat().st_size > 0, f"Empty installer: {path}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def entry(path, kind):
    require(SAFE_NAME.fullmatch(path.name), f"Invalid installer name: {path.name}")
    return {"name": path.name, "format": kind, "size": path.stat().st_size,
            "sha256": digest(path)}


@contextmanager
def verified_output(output):
    """Expose the final directory only after all copies have been checked."""
    require(not output.exists() and not output.is_symlink(),
            f"Output already exists: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    # A sibling temporary directory keeps the final rename on the same filesystem.
    # The runner owns this directory; this is not a concurrent-writer protocol.
    with tempfile.TemporaryDirectory(prefix=".release-", dir=output.parent) as temp:
        directory = Path(temp) / "payload"
        directory.mkdir()
        yield directory
        require(not output.exists() and not output.is_symlink(),
                f"Output already exists: {output}")
        directory.rename(output)


def stage(platform, sha, bundle_dir, output):
    require(SHA.fullmatch(sha), "Invalid source SHA")
    records, sources = [], []
    for kind, suffix in FORMATS[platform].items():
        directory = bundle_dir / kind
        require(directory.is_dir() and not directory.is_symlink(),
                f"Missing or invalid bundle directory: {directory}")
        matches = sorted(p for p in directory.iterdir() if p.name.endswith(suffix))
        require(len(matches) == 1, f"Expected exactly one {kind}, found {len(matches)}")
        path = matches[0]
        records.append(entry(path, kind))
        sources.append(path)
    require(len({record["name"].casefold() for record in records}) == len(records),
            "Duplicate installer names")
    with verified_output(output) as directory:
        for path in sources:
            shutil.copyfile(path, directory / path.name)
        manifest = {"source_sha": sha, "platform": platform, "installers": records}
        (directory / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n",
                                                 encoding="utf-8")
        # Verify the staged bytes too, not just the source bundle directory.
        verify_platform(directory, platform, sha)


def verify_platform(directory, platform, sha):
    require(directory.is_dir() and not directory.is_symlink(), "Invalid artifact directory")
    manifest = directory / "manifest.json"
    data, manifest_bytes = read_manifest(manifest)
    require(isinstance(data, dict) and set(data) == {"source_sha", "platform", "installers"},
            "Invalid manifest fields")
    require(data["source_sha"] == sha and data["platform"] == platform,
            "Source SHA or platform mismatch")
    records = data["installers"]
    require(isinstance(records, list) and len(records) == len(FORMATS[platform]),
            "Invalid installer count")
    names, kinds, sources = set(), set(), []
    for record in records:
        require(isinstance(record, dict) and set(record) == {"name", "format", "size", "sha256"},
                "Invalid installer record")
        name, kind = record["name"], record["format"]
        require(isinstance(name, str) and SAFE_NAME.fullmatch(name), "Invalid installer name")
        require(isinstance(kind, str) and kind in FORMATS[platform] and kind not in kinds,
                "Invalid or duplicate installer format")
        require(name.endswith(FORMATS[platform][kind]), "Installer extension mismatch")
        require(name.casefold() not in names, "Duplicate installer names")
        require(type(record["size"]) is int and record["size"] > 0, "Invalid installer size")
        require(isinstance(record["sha256"], str) and CHECKSUM.fullmatch(record["sha256"]),
                "Invalid installer SHA-256")
        path = directory / name
        require(path.is_file() and not path.is_symlink(), f"Not a regular installer: {path}")
        require(path.stat().st_size == record["size"], f"Installer size mismatch: {name}")
        require(entry(path, kind) == record, f"Installer integrity mismatch: {name}")
        names.add(name.casefold())
        kinds.add(kind)
        sources.append(path)
    require(kinds == set(FORMATS[platform]), "Missing installer format")
    require({path.name for path in directory.iterdir()} ==
            {"manifest.json", *(path.name for path in sources)}, "Unexpected artifact files")
    return sources, records, manifest, manifest_bytes


def verify(input_dir, sha, output):
    require(SHA.fullmatch(sha), "Invalid source SHA")
    require(input_dir.is_dir() and not input_dir.is_symlink(), "Invalid download directory")
    require({p.name for p in input_dir.iterdir()} ==
            {f"artifacts-{platform}" for platform in FORMATS}, "Unexpected or missing platform")
    files = []
    for platform in FORMATS:
        sources, records, manifest, manifest_bytes = verify_platform(
            input_dir / f"artifacts-{platform}", platform, sha)
        files.extend((path, path.name, record["size"], record["sha256"])
                     for path, record in zip(sources, records))
        files.append((manifest, f"{platform}-manifest.json", len(manifest_bytes),
                      hashlib.sha256(manifest_bytes).hexdigest()))
    require(len({name.casefold() for _, name, _, _ in files}) == len(files),
            "Release asset collision")
    # Compare copies against the original validation, not a second read of the input.
    with verified_output(output) as directory:
        for path, name, size, checksum in files:
            destination = directory / name
            shutil.copyfile(path, destination)
            require(digest(destination) == checksum and destination.stat().st_size == size,
                    f"Final release copy integrity mismatch: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    stage_parser = commands.add_parser("stage")
    stage_parser.add_argument("--platform", required=True, choices=FORMATS)
    stage_parser.add_argument("--bundle-dir", required=True, type=Path)
    verify_parser = commands.add_parser("verify")
    verify_parser.add_argument("--input", required=True, type=Path)
    for command in (stage_parser, verify_parser):
        command.add_argument("--sha", required=True)
        command.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    try:
        if args.command == "stage":
            stage(args.platform, args.sha, args.bundle_dir, args.output)
        else:
            verify(args.input, args.sha, args.output)
    except (OSError, ValueError, TypeError) as error:
        print(f"Release artifact validation failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
