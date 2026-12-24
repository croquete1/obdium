"""Read bounded OBDb inputs for the development registry builder, without extraction."""

import base64
import gzip
import io
import json
import re
import sys
import tarfile

MAX_COMPRESSED = 32 * 1024 * 1024
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_MEMBERS = 20000
MAX_FILE = 8 * 1024 * 1024
DEFINITION = "signalsets/v3/default.json"


def read_inputs(stream):
    compressed = stream.read(MAX_COMPRESSED + 1)
    if len(compressed) > MAX_COMPRESSED:
        raise ValueError("archive exceeds download limit")
    with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as source:
        data = source.read(MAX_ARCHIVE + 1)
    if len(data) > MAX_ARCHIVE:
        raise ValueError("archive exceeds expansion limit")

    root = None
    files = {}
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:") as archive:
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
