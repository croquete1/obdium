"""Read bounded OBDb inputs for the development registry builder, without extraction."""

import base64
import gzip
import io
import json
import re
import sys
import tarfile
import tempfile

MAX_COMPRESSED = 32 * 1024 * 1024
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_MEMBERS = 20000
MAX_FILE = 8 * 1024 * 1024
EXPANSION_CHUNK = 128 * 1024
EXPANSION_MEMORY = 1024 * 1024
DEFINITION = "signalsets/v3/default.json"


def copy_bounded(source, destination, limit, error):
    total = 0
    while chunk := source.read(min(EXPANSION_CHUNK, limit - total + 1)):
        total += len(chunk)
        if total > limit:
            raise ValueError(error)
        if destination.write(chunk) != len(chunk):
            raise OSError("cannot write complete temporary archive")
    destination.seek(0)


def read_inputs(stream):
    # Validate the complete compressed input before decoding it, then the
    # complete gzip stream before inspecting tar metadata, as before.
    # Spool large expansions instead of retaining up to 64 MiB in RAM.
    # Random access avoids a linear skip through attacker-declared tar sizes.
    with tempfile.SpooledTemporaryFile(max_size=EXPANSION_MEMORY, mode="w+b") as expanded:
        with io.BytesIO() as compressed:
            copy_bounded(stream, compressed, MAX_COMPRESSED, "archive exceeds download limit")
            with gzip.GzipFile(fileobj=compressed) as source:
                copy_bounded(source, expanded, MAX_ARCHIVE, "archive exceeds expansion limit")
        return read_archive(expanded)


def read_archive(expanded):
    root = None
    files = {}
    with tarfile.open(fileobj=expanded, mode="r:") as archive:
        for index, member in enumerate(archive):
            if index >= MAX_MEMBERS:
                raise ValueError("too many entries")
            parts = member.name.split("/")
            if root is None:
                root = parts[0]
            if parts[0] != root or "\\" in member.name or any(
                part in {"", ".", ".."} for part in parts
            ):
                raise ValueError("invalid archive path")
            if member.isdir():
                continue
            path = "/".join(parts[1:])
            if path not in {"LICENSE", DEFINITION} and not re.search(
                r"\.22[0-9A-F]{4}[^/]*\.yaml$", path
            ):
                continue
            if (not member.isfile() or member.issparse() or path in files
                    or not 0 <= member.size <= MAX_FILE):
                raise ValueError("invalid registry input")
            with archive.extractfile(member) as source:
                files[path] = source.read()
    if not files.get("LICENSE", b"").strip().startswith(b"Attribution-ShareAlike 4.0 International"):
        raise ValueError("unexpected licence")
    definition = files.pop(DEFINITION)
    del files["LICENSE"]
    return {
        "definition": base64.b64encode(definition).decode("ascii"),
        "tests": {name: text.decode("utf8") for name, text in files.items()},
    }


if __name__ == "__main__":
    json.dump(read_inputs(sys.stdin.buffer), sys.stdout)
