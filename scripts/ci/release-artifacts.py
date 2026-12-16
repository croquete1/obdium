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
from pathlib import Path


FORMATS = {
    "linux": {"deb": ".deb", "rpm": ".rpm", "appimage": ".AppImage"},
    "windows": {"msi": ".msi", "nsis": ".exe"},
}
SAFE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]{0,199}")
SHA = re.compile(r"[0-9a-f]{40}")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique_json_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"Duplicate manifest key: {key}")
        result[key] = value
    return result


def digest(path):
    require(path.is_file() and not path.is_symlink(), f"Not a regular installer: {path}")
    require(path.stat().st_size > 0, f"Empty installer: {path}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def entry(path, kind):
    require(SAFE_NAME.fullmatch(path.name), f"Invalid installer name: {path.name}")
    return {"name": path.name, "format": kind, "size": path.stat().st_size,
            "sha256": digest(path)}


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
    output.mkdir(parents=True, exist_ok=False)
    for path in sources:
        shutil.copyfile(path, output / path.name)
    manifest = {"source_sha": sha, "platform": platform, "installers": records}
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n",
                                          encoding="utf-8")
    # Verify the staged bytes too, not just the source bundle directory.
    verify_platform(output, platform, sha)


def verify_platform(directory, platform, sha):
    require(directory.is_dir() and not directory.is_symlink(), "Invalid artifact directory")
    manifest = directory / "manifest.json"
    require(manifest.is_file() and not manifest.is_symlink(), "Missing or invalid manifest")
    data = json.loads(manifest.read_text(encoding="utf-8"),
                      object_pairs_hook=unique_json_object)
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
        path = directory / name
        require(entry(path, kind) == record, f"Installer integrity mismatch: {name}")
        names.add(name.casefold())
        kinds.add(kind)
        sources.append(path)
    require(kinds == set(FORMATS[platform]), "Missing installer format")
    require({path.name for path in directory.iterdir()} ==
            {"manifest.json", *(path.name for path in sources)}, "Unexpected artifact files")
    return sources, manifest


def verify(input_dir, sha, output):
    require(SHA.fullmatch(sha), "Invalid source SHA")
    require(input_dir.is_dir() and not input_dir.is_symlink(), "Invalid download directory")
    require({p.name for p in input_dir.iterdir()} ==
            {f"artifacts-{platform}" for platform in FORMATS}, "Unexpected or missing platform")
    files = []
    for platform in FORMATS:
        sources, manifest = verify_platform(input_dir / f"artifacts-{platform}", platform, sha)
        files.extend((path, path.name) for path in sources)
        files.append((manifest, f"{platform}-manifest.json"))
    require(len({name.casefold() for _, name in files}) == len(files), "Release asset collision")
    # Do not expose a partial verified release directory if validation fails.
    output.mkdir(parents=True, exist_ok=False)
    for path, name in files:
        shutil.copyfile(path, output / name)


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
