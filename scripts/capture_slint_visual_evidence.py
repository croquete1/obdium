"""Capture actual Slint windows under Xvfb; no vehicle data, no third-party modules."""
import hashlib
import itertools
import json
import os
import re
from pathlib import Path
import struct
import subprocess
import sys
import zlib


PAGES = ("live", "diagnostics", "vehicle", "demo", "recordings", "settings", "console")
SIZES = ((960, 540), (1440, 880))


def cases():
    for page, appearance, language, size in itertools.product(
        range(1, len(PAGES) + 1), (1, 2), ("en", "pt_PT"), SIZES
    ):
        yield page, appearance, language, *size, "open", 1.0, "default"
    for scale in (1.25, 1.5, 2.0):
        yield 2, 1, "pt_PT", 960, 540, "open", scale, "default"
    yield 1, 0, "en", 960, 540, "closed", 1.0, "default"
    yield 6, 2, "pt_PT", 960, 540, "closed", 1.0, "default"
    for appearance, language in itertools.product((1, 2), ("en", "pt_PT")):
        for size in SIZES:
            yield 1, appearance, language, *size, "closed", 1.0, "chart"
            yield 2, appearance, language, *size, "closed", 1.0, "frame"
            yield 5, appearance, language, *size, "closed", 1.0, "recorded-chart"
            yield 6, appearance, language, *size, "open", 1.0, "imported"
            for recording in ("capture-consent", "capture-active", "capture-unsaved"):
                yield 6, appearance, language, *size, "open", 1.0, recording
            yield 3, appearance, language, *size, "open", 1.0, "catalogue"
            yield 3, appearance, language, *size, "open", 1.0, "catalogue-install"


def monitor_cases():
    # Keep the existing desktop matrix intact. The small screen stresses
    # the open sidebar, the larger window shows the four-panel comparison.
    for appearance, language, size, view in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES, ("selection", "panels", "compare", "histogram", "export")
    ):
        panels = "open" if size[0] <= 1024 else "closed"
        yield 1, appearance, language, *size, panels, 1.0, f"monitor-{view}"


def png_chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(
        ">I", zlib.crc32(kind + data) & 0xFFFFFFFF
    )


def convert_ppm(source, target, expected_width, expected_height):
    with source.open("rb") as stream:
        if stream.readline() != b"P6\n":
            raise ValueError("unexpected snapshot format")
        width, height = map(int, stream.readline().split())
        if (width, height) != (expected_width, expected_height):
            raise ValueError(
                f"actual snapshot {width}x{height}, expected {expected_width}x{expected_height}"
            )
        if stream.readline() != b"255\n":
            raise ValueError("unexpected snapshot color depth")
        stride = width * 3
        pixels = stream.read(stride * height + 1)
    if len(pixels) != stride * height:
        raise ValueError("invalid snapshot byte count")
    first = pixels[:3]
    if pixels == first * (width * height):
        raise ValueError("uniform snapshot: no visible rendered content")
    raw = b"".join(b"\0" + pixels[i:i + stride] for i in range(0, len(pixels), stride))
    png = (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + png_chunk(b"IDAT", zlib.compress(raw))
        + png_chunk(b"IEND", b"")
    )
    with target.open("xb") as stream:
        stream.write(png)
    return hashlib.sha256(png).hexdigest()


def validate_render_report(stdout, expected_width, expected_height, expected_scale):
    reports = re.findall(
        r"^Visual evidence: (\d+)x(\d+), Slint scale ([0-9.]+)$",
        stdout, re.MULTILINE,
    )
    if len(reports) != 1:
        raise ValueError("missing or ambiguous native render report")
    width, height, scale = reports[0]
    if (int(width), int(height), float(scale)) != (
        expected_width, expected_height, expected_scale
    ):
        raise ValueError(f"unexpected native render report: {reports[0]}")
    return float(scale)


def capture_matrix(binary, directory):
    binary = binary.resolve(strict=True)
    directory.mkdir()
    manifest = []
    for page, appearance, language, width, height, panels, scale, fixture in itertools.chain(
        cases(), monitor_cases()
    ):
        theme = ("system", "light", "dark")[appearance]
        name = f"{PAGES[page - 1]}-{theme}-{language}-{width}x{height}-{panels}-{scale:g}-{fixture}"
        ppm = directory / f"{name}.ppm"
        png = directory / f"{name}.png"
        env = dict(os.environ, SLINT_SCALE_FACTOR=str(scale), SLINT_BACKEND="winit-software")
        completed = subprocess.run(
            [str(binary), "--visual-evidence", str(ppm), str(page), str(appearance),
             language, str(width), str(height), panels, fixture],
            env=env, check=True, timeout=15, stdout=subprocess.PIPE, text=True,
        )
        physical_width, physical_height = round(width * scale), round(height * scale)
        actual_scale = validate_render_report(
            completed.stdout, physical_width, physical_height, scale
        )
        digest = convert_ppm(ppm, png, physical_width, physical_height)
        ppm.unlink()
        manifest.append({
            "file": png.name, "sha256": digest, "page": PAGES[page - 1],
            "language": language, "theme": theme, "panels": panels,
            "logical_size": [width, height], "physical_size": [physical_width, physical_height],
            "slint_scale_factor": actual_scale, "fixture": fixture,
        })
    (directory / "manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: capture_slint_visual_evidence.py BINARY NEW_OUTPUT_DIR")
    capture_matrix(Path(sys.argv[1]), Path(sys.argv[2]))
