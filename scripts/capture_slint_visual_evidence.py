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
SIZES = ((960, 540), (1024, 768), (1440, 880))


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


def wide_chart_cases():
    # Keep both initial navigation choices. Wide view may borrow the menu
    # area but must not force a hidden readings pane back onto the screen.
    for appearance, language, size in itertools.product((1, 2), ("en", "pt_PT"), SIZES):
        yield 1, appearance, language, *size, "closed", 1.0, "monitor-detail-wide"
        for fixture in ("monitor-detail-wide", "monitor-distribution-wide", "monitor-ecu-wide",
                        "monitor-session-cursor-wide"):
            yield 1, appearance, language, *size, "open", 1.0, fixture
        for fixture in ("playback-panels-wide", "playback-connected-wide", "playback-session-cursor-wide"):
            yield 5, appearance, language, *size, "open", 1.0, fixture


def collapsed_pending_cases():
    for appearance, language, size in itertools.product((1, 2), ("en", "pt_PT"), SIZES):
        yield 5, appearance, language, *size, "closed", 1.0, "playback-session-pending"


def recorded_pair_cases():
    # Keep the file paused at 42 s while the user visits an unpaired
    # observation at 12 s. Both a side legend and an inline key must work.
    for appearance, language, size, panels in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES, ("open", "closed"),
    ):
        yield 5, appearance, language, *size, panels, 1.0, "playback-ecu"


def trend_inspection_cases():
    for appearance, language, size in itertools.product((1, 2), ("en", "pt_PT"), SIZES):
        yield 1, appearance, language, *size, "closed", 1.0, "chart-cursor"
        yield 5, appearance, language, *size, "closed", 1.0, "recorded-chart-cursor"
        yield 5, appearance, language, *size, "closed", 1.0, "recorded-chart-reference"
        yield 5, appearance, language, *size, "closed", 1.0, "recorded-chart-distribution"
        yield 1, appearance, language, *size, "closed", 1.0, "chart-zoom"
        yield 5, appearance, language, *size, "closed", 1.0, "recorded-chart-zoom"


def local_workspace_cases():
    # Live opens the adapter form and recordings already own their layout.
    # Capture the other destinations without forcing a manual expansion.
    for page, appearance, language, size in itertools.product(
        (2, 3, 4, 6, 7), (1, 2), ("en", "pt_PT"), SIZES
    ):
        yield page, appearance, language, *size, "automatic", 1.0, "default"


def expanded_sidebar_cases():
    # The wide layout otherwise only exercises the card with the menu closed.
    for appearance, language, fixture in itertools.product(
        (1, 2), ("en", "pt_PT"), ("monitor-detail", "monitor-distribution")
    ):
        yield 1, appearance, language, 1440, 880, "open", 1.0, fixture


def desktop_grid_cases():
    # Keep the original closed-panel captures. At the same desktop size
    # the live grid also has to fit beside navigation and the readings.
    for appearance, language, view in itertools.product(
        (1, 2), ("en", "pt_PT"), ((1, "monitor-export"), (5, "playback-panels"))
    ):
        page, fixture = view
        yield page, appearance, language, 1440, 880, "open", 1.0, fixture


def monitor_cases():
    # Keep the existing desktop matrix intact. The small screen stresses
    # the open sidebar, the larger window shows the four-panel comparison.
    for appearance, language, size, view in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES,
        ("selection", "panels", "compare", "histogram", "export", "detail", "distribution", "ecu"),
    ):
        panels = "open" if size[0] <= 1024 else "closed"
        yield 1, appearance, language, *size, panels, 1.0, f"monitor-{view}"


def session_monitor_cases():
    # Keep both sidebars open. A pending request swaps the available
    # session action and must never make cancellation scroll away.
    for appearance, language, size, view in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES, ("selection", "running", "pending", "export")
    ):
        yield 1, appearance, language, *size, "open", 1.0, f"monitor-session-{view}"


def playback_cases():
    for appearance, language, size, view in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES, ("open", "panels", "compare", "shared", "copy", "connected")
    ):
        panels = "open" if size[0] <= 1024 or view == "connected" else "closed"
        yield 5, appearance, language, *size, panels, 1.0, f"playback-{view}"


COMPARISON_FIXTURES = ("monitor-cursor", "monitor-session-cursor", "playback-cursor", "playback-isolated")


def comparison_cases():
    # Keep both the ordinary comparison and the inspected state. At 12 s
    # one ECU has no speed sample. At 42 s both respond. The isolated
    # recording has a different number of distinct times.
    for appearance, language, size, fixture in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES,
        COMPARISON_FIXTURES,
    ):
        page = 5 if fixture.startswith("playback-") else 1
        panels = "open" if size[0] <= 1024 or fixture == "monitor-session-cursor" else "closed"
        yield page, appearance, language, *size, panels, 1.0, fixture


MONITOR_KEYS = ("monitor-compare", "monitor-cursor", "monitor-session-compare", "monitor-session-cursor")


def lane_cases():
    # Keep both the six-trace session and the five-trace demonstration.
    for appearance, language, size in itertools.product((1, 2), ("en", "pt_PT"), SIZES):
        panels = "open" if size[0] <= 1024 else "closed"
        for page, fixture in ((1, "monitor-lanes"), (1, "monitor-session-lanes"), (5, "playback-session-lanes")):
            yield page, appearance, language, *size, panels, 1.0, fixture
        if size == (960, 540):
            for page, fixture in ((1, "monitor-session-lanes-wide"), (5, "playback-session-lanes-wide")):
                yield page, appearance, language, *size, "closed", 1.0, fixture


def pinned_lane_cases():
    for page, appearance, language, width, height, panels, scale, fixture in lane_cases():
        if fixture in ("monitor-session-lanes", "playback-session-lanes"):
            for mode in ((panels, "closed") if (width, height) == (960, 540) else (panels,)):
                yield page, appearance, language, width, height, mode, scale, fixture.replace("-lanes", "-pin")


def interval_cases():
    for *fields, fixture in pinned_lane_cases():
        yield (*fields, fixture.replace("-pin", "-interval"))


def inspected_interval_cases():
    for *fields, fixture in pinned_lane_cases():
        yield (*fields, fixture.replace("-pin", "-inspect"))


def custom_history_cases():
    for appearance, language, size, panels in itertools.product((1, 2), ("en", "pt_PT"), SIZES, ("open", "closed")):
        yield 2, appearance, language, *size, panels, 1.0, "custom-history"
        yield 2, appearance, language, *size, panels, 1.0, "custom-difference"
        yield 2, appearance, language, *size, panels, 1.0, "custom-statistics"
        yield 2, appearance, language, *size, panels, 1.0, "custom-quartiles"
        yield 2, appearance, language, *size, panels, 1.0, "custom-gaps"
        yield 2, appearance, language, *size, panels, 1.0, "custom-anchor"
        yield 2, appearance, language, *size, panels, 1.0, "custom-zoom"
        yield 2, appearance, language, *size, panels, 1.0, "custom-histogram"


def recording_picker_cases():
    # Keep both side panels at their real connected widths.
    for appearance, language, size in itertools.product((1, 2), ("en", "pt_PT"), SIZES):
        yield 5, appearance, language, *size, "open", 1.0, "recording-picker"


def card_cases():
    # Live priorities and pagination, a recorded absence and a real zero in search results.
    for page, *fields, fixture in pinned_lane_cases():
        yield (page, *fields, fixture.replace("-pin", "-cards"))
        if page == 5:
            yield (page, *fields, "playback-cards")
    for appearance, language in itertools.product((1, 2), ("en", "pt_PT")):
        yield 5, appearance, language, 960, 540, "open", 1.0, "playback-connected-cards"


def file_map_cases():
    # Keep both the observed zero offline and a dated absence beside a connected session.
    for page, *fields, fixture in pinned_lane_cases():
        if page == 5:
            yield (page, *fields, "playback-map")
            yield (page, *fields, "playback-session-map")


def focused_file_map_cases():
    for *fields, fixture in file_map_cases():
        if fixture == "playback-session-map":
            yield (*fields, fixture + "-detail")


def connected_file_map_cases():
    # Keep both the navigation and the connection form on screen.
    for appearance, language, suffix in itertools.product((1, 2), ("en", "pt_PT"), ("", "-detail")):
        yield 5, appearance, language, 960, 540, "open", 1.0, "playback-connected-map" + suffix


def scaled_lane_cases():
    # The compact window fits the CI display even at double density.
    for page, appearance, language, width, height, panels, _, fixture in lane_cases():
        if (width, height) == (960, 540):
            for scale in (1.25, 1.5, 2.0):
                yield page, appearance, language, width, height, panels, scale, fixture


def monitor_key_cases():
    # Closing the panels should leave a full-width plot and a legible
    # key. Also check six running sources with the readings pane open.
    for appearance, language in itertools.product((1, 2), ("en", "pt_PT")):
        for fixture in MONITOR_KEYS:
            yield 1, appearance, language, 960, 540, "closed", 1.0, fixture
        for size in SIZES:
            yield 1, appearance, language, *size, "open", 1.0, "monitor-session-compare"


TIMELINE_SESSION_FIXTURES = (
    "playback-session", "playback-session-compare", "playback-session-cursor", "playback-session-pending",
)


def timeline_session_cases():
    # Keep navigation open while reviewing a file in a simulated session.
    # An idle session lends its space to readings. Also exercise the full
    # adapter form with an operation pending and cancellation available.
    for appearance, language, size, fixture in itertools.product(
        (1, 2), ("en", "pt_PT"), SIZES, TIMELINE_SESSION_FIXTURES
    ):
        yield 5, appearance, language, *size, "open", 1.0, fixture


def compact_timeline_cases():
    # Closing the menu gives a short window enough width for two columns
    # but no extra height for the lower graphs or a six-row legend.
    for appearance, language, fixture in itertools.product(
        (1, 2), ("en", "pt_PT"),
        ("playback-panels", "playback-compare", "playback-cursor",
         "playback-session", "playback-session-compare", "playback-session-cursor"),
    ):
        yield 5, appearance, language, 960, 540, "closed", 1.0, fixture


def png_chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(
        ">I", zlib.crc32(kind + data) & 0xFFFFFFFF
    )


def expanded_checks(fixture, panels, appearance):
    wide = fixture.endswith("-wide")
    view = fixture.removesuffix("-wide")
    if view in ("monitor-detail", "monitor-distribution") and (wide or panels == "open"):
        return appearance, view == "monitor-distribution", wide
    # The connected example keeps the adapter controls. Some widths
    # also show a readings pane. Require the whole frame in both cases.
    if wide and view in ("playback-panels", "playback-connected"):
        return appearance, False, view == "playback-panels"
    return None


def validate_custom_histogram(pixels, width, height, appearance):
    """The five difference bins contain 0, 2, 10, 8 and 2 valid pairs."""
    ink = bytes.fromhex("166675" if appearance == 1 else "79cad2")
    pattern = re.compile(b"(?:" + re.escape(ink) + b"){12,}")
    # Locate full-width sections of the bars, excluding rounded corners.
    columns = {}
    stride = width * 3
    for y in range(height):
        for run in pattern.finditer(pixels[y * stride:(y + 1) * stride]):
            if run.start() % 3:
                continue
            x = run.start() // 3
            length = len(run.group()) // 3
            bars = columns.setdefault(x, [])
            if bars and bars[-1][1] == y - 1:
                top, _, longest = bars.pop()
                bars.append((top, y, max(longest, length)))
            else:
                bars.append((y, y, length))
    for x, bars in columns.items():
        sizes = [size for top, end, size in bars if end - top >= 7]
        if len(sizes) == 4 and all(abs(size - sizes[1] * count / 10) <= 2
                                   for size, count in zip(sizes, (2, 10, 8, 2))):
            return x, round(sizes[1] * 22 / 10), [end for top, end, _ in bars if end - top >= 7]
    raise ValueError(f"misaligned or incorrect custom PID histogram at {width}x{height}")


def validate_band_attempts(pixels, width, height, appearance, geometry):
    """The selected request is a gap. Each complete pair has one foreground tick."""
    x, span, bottoms = geometry
    ink = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")
    pattern = re.compile(b"(?:" + re.escape(ink) + b")+")
    for bottom, expected in zip(bottoms, (2, 10, 8, 2), strict=True):
        counts = []
        for y in range(bottom + 1, min(height, bottom + 13)):
            start = (y * width + x) * 3
            row = pixels[start:start + span * 3]
            counts.append(sum(m.start() % 3 == 0 for m in pattern.finditer(row)))
        if counts.count(expected) < 3:
            raise ValueError(f"incorrect histogram attempts at {width}x{height}: {expected} expected")


def validate_custom_scale(pixels, width, height, appearance):
    """The 64 s example has five value guides and five equidistant time ticks."""
    stride = width * 3
    if len(pixels) != stride * height:
        raise ValueError("invalid custom scale image")
    grid, tick = {
        1: (bytes.fromhex("82939b"), bytes.fromhex("25323a")),
        2: (bytes.fromhex("61747d"), bytes.fromhex("e5edf0")),
    }[appearance]
    guides = []
    for y in range(height):
        row = pixels[y * stride:(y + 1) * stride]
        if row.count(grid) >= width // 5:
            guides.append(y)
            continue
        if len(guides) != 5 or y - guides[-1] > height // 10:
            continue
        if any(abs(4 * (line - guides[0]) - i * (guides[-1] - guides[0])) > 4
               for i, line in enumerate(guides)):
            raise ValueError("misaligned custom scale")
        marks = [m.start() // 3 for m in re.finditer(re.escape(tick * 3), row) if m.start() % 3 == 0]
        for i in range(len(marks) - 4):
            group = marks[i:i + 5]
            span = group[-1] - group[0]
            if span >= width // 3 and all(
                abs(4 * (x - group[0]) - j * span) <= 4 for j, x in enumerate(group)
            ):
                return
    raise ValueError("missing custom scale or time ticks")


def validate_custom_anchor(pixels, width, height, appearance):
    """Check that the 4 s reference and 12 s cursor occupy the same 64 s time axis."""
    def verticals(color):
        ink = re.compile(re.escape(bytes.fromhex(color) * 2))
        hits = {}
        for y in range(220, height - 100):
            for mark in ink.finditer(pixels[y * width * 3:(y + 1) * width * 3]):
                if mark.start() % 3 == 0:
                    x = mark.start() // 3
                    hits[x] = hits.get(x, 0) + 1
        return sorted(x for x, count in hits.items() if count >= 48)

    accents = verticals("166675" if appearance == 1 else "79cad2")
    cursors = verticals("25323a" if appearance == 1 else "e5edf0")
    # The chart has a two-pixel focus ring. Its right edge is 9 px
    # beyond the plotting area. Time spans 2% through 98% of that area.
    if len(accents) >= 3:
        for anchor in accents[1:-1]:
            expected = anchor + (accents[-1] - 9 - anchor) * 0.12 / 0.92
            if any(cursor > anchor and abs(cursor - expected) <= 2 for cursor in cursors):
                return
    raise ValueError(f"missing or misplaced custom reference at {width}x{height}")


def validate_gap_inspection(pixels, width, height, appearance):
    """Both per-ECU strips must survive resizing, including the selected tick."""
    ink = bytes.fromhex("87551d" if appearance == 1 else "f2bf75")
    # At minimum width the outline of the selected slot leaves six solid pixels.
    tick = re.compile(b"(?:" + re.escape(ink) + b"){5,}")
    stride = 3 * width
    counts = (len(tick.findall(pixels[y * stride:(y + 1) * stride])) for y in range(height))
    # Chart ticks are three pixels tall. The inspection strips use 20.
    strips = [(count, rows) for count, group in itertools.groupby(counts)
              if count and (rows := sum(1 for _ in group)) >= 8]
    if strips != [(3, 20), (4, 20)]:
        raise ValueError(f"missing or clipped ECU inspection strips at {width}x{height}: {strips[:5]}")


def validate_custom_statistics(pixels, width, height, appearance):
    """The example loses three primary readings, four peer readings and five pairs."""
    warning = bytes.fromhex("87551d" if appearance == 1 else "f2bf75")
    runs = []
    for y in range(height):
        row = pixels[3 * width * y:3 * width * (y + 1)]
        x = 0
        count = 0
        # The chart below has its own gap markers, at most eight pixels
        # wide. Each table slot spans at least 15 px at the smallest size.
        marker = warning * 10
        while (start := row.find(marker, x)) != -1:
            count += 1
            x = start + len(marker)
            while row[x:x + 3] == warning:
                x += 3
        if count >= 3:
            runs.append(count)
    if runs != [3] * 8 + [4] * 8 + [5] * 8:
        raise ValueError(f"missing or clipped custom PID gap strips at {width}x{height}: {runs[:32]}")


def validate_file_peak(pixels, appearance):
    """The compact playback example has a 42 s domain and a first peak at 4 s."""
    ink = bytes.fromhex("166675" if appearance == 1 else "79cad2")
    # Both menu widths are supported at 960 x 540. Locate the opaque
    # vertical frame edges independently of the dashed observation marker.
    edge = bytes.fromhex("82939b" if appearance == 1 else "61747d")
    edges = [
        x for x in range(470, 950)
        if sum(pixels[3 * (960 * y + x):3 * (960 * y + x + 1)] == edge for y in range(310, 500)) >= 120
    ]
    if len(edges) != 2 or edges[1] - edges[0] < 400:
        raise ValueError(f"missing or ambiguous peak frame: {edges[:3]}")
    # This two-speed fixture has a 52 px value axis and an 8 px end inset.
    start, end = edges[0] + 52, edges[1] + 1 - 8
    expected = round(start + (end - start) * (0.02 + 0.96 * 4 / 42))
    # Count separate dashes to exclude strokes of the data series or text.
    for x in range(expected - 4, expected + 5):
        hits = [y for y in range(310, 500)
                if pixels[3 * (960 * y + x):3 * (960 * y + x + 1)] == ink]
        if sum(b - a >= 4 for a, b in zip(hits, hits[1:])) >= 12:
            # The signed mean uses a horizontal guide in the readings pane.
            # Require enough ink to exclude a short text label or a single bar.
            guide = bytes.fromhex("24613d" if appearance == 1 else "8dd4ab")
            if not any(
                pixels[3 * (960 * y + 260):3 * (960 * y + 470)].count(guide) >= 60
                for y in range(340, 450)
            ):
                raise ValueError("missing signed mean in difference plot")
            return
    raise ValueError("missing peak at the first maximum difference")


def validate_pair_ticks(pixels, width, left, top, appearance):
    """The recording spans 42 s. Check five evenly spaced, opaque time ticks."""
    ink = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")
    # Ignore rounded corners and the value ruler. A vertical cursor by itself
    # is only two pixels wide. Require a solid three-by-four mark.
    def opaque(x, y):
        start = (width * y + x) * 3
        return pixels[start:start + 9] == ink * 3

    marks = [x for x in range(left + 14, left + 240)
             if all(opaque(x, y) for y in range(top + 3, top + 7))]
    for first in marks:
        for last in reversed(marks):
            if last - first < 160:
                break
            if all(any(abs(x - (first + (last - first) * i / 4)) <= 1 for x in marks)
                   for i in range(1, 4)):
                return
    raise ValueError("Missing or uneven difference time ticks")


def validate_pair_viewport(pixels, width, height, appearance, *, recorded_peak=False):
    """Keep the difference plot, time labels and both jump controls in view."""
    if len(pixels) != width * height * 3:
        raise ValueError("invalid paired image size")
    # The compact and full readings panes start at x <= 232, including
    # the 220px menu. Look only here, away from the overlaid traces.
    edge = bytes.fromhex({1: "82939b", 2: "61747d"}[appearance]) * 180
    rows = []
    for y in range(120, height):
        line = pixels[y * width * 3:(y * width + 450) * 3]
        x = line.find(edge)
        if x >= 0 and x % 3 == 0:
            rows.append((x // 3, y))
    if len(rows) != 2 or rows[0][0] != rows[1][0] or rows[1][1] - rows[0][1] < 82:
        raise ValueError(f"missing difference plot at {width}x{height}: {rows[:3]}")
    if recorded_peak:
        validate_pair_ticks(pixels, width, *rows[0], appearance)
    # Reserve the tick row, 36px jump buttons, spacing and viewport inset.
    if height - rows[1][1] < 76:
        raise ValueError(f"clipped unpaired controls at {width}x{height}: {rows}")


def validate_expanded_viewport(pixels, width, height, appearance, distribution=False, wide=False):
    """Both rounded frame edges must be visible around the expanded graph."""
    if len(pixels) != width * height * 3:
        raise ValueError("invalid expanded image size")
    # Bars may use the same ink. Require a single continuous run through
    # the centre of the card, beyond the legend and wider than any bin.
    accent = bytes.fromhex({1: "166675", 2: "79cad2"}[appearance])
    edge = accent * (width // 3)
    stride = width * 3
    rows = []
    for y in range(height):
        row = pixels[y * stride + width // 2 * 3:(y + 1) * stride]
        start = row.find(edge)
        if start >= 0 and start % 3 == 0:
            rows.append(y)
    if len(rows) != 2 or rows[1] - rows[0] < 190:
        raise ValueError(f"clipped expanded chart: {width}x{height}, edges {rows[:3]}")
    if wide:
        # At 960 px even the readings panel leaves 640 px of chart.
        # Require a meaningful increase over the regular 420 px frame,
        # including a full-height plot, not just a working F11 toggle.
        wide_edge = accent * (width * 3 // 5)
        if rows[1] - rows[0] < 250 or any(
            pixels[y * stride:(y + 1) * stride].find(wide_edge) < 0 for y in rows
        ):
            raise ValueError(f"short or narrow wide chart: {width}x{height}, edges {rows}")
    if distribution:
        # The selected interval has eight samples with decimal endpoints.
        # A taller row means the final digits spilled onto a separate line.
        # At 1440 px the first bar and both frame rules start before the
        # screen midpoint. Only search to the left of the actual frame.
        top = pixels[rows[0] * stride:(rows[0] + 1) * stride]
        end = min(width // 2 * 3, top.find(edge))
        # Only the readings pane immediately before the frame contains
        # the table. The navigation selection uses the same accent.
        start = max(0, top.find(edge) - 310 * 3)
        rule = accent * 128
        bounds = [y for y in range(height // 4, height)
                  if rule in pixels[y * stride + start:y * stride + end]]
        if len(bounds) != 2 or not 22 <= bounds[1] - bounds[0] <= 29:
            raise ValueError(f"missing or wrapped interval limits: {bounds[:3]}")


def validate_card_statistics(pixels, width, appearance, left, right, caption_top):
    """Check all three lines and the lower edge of a known session card."""
    stride = width * 3
    # Stay inside the card with either navigation width. Its one-pixel
    # border precedes a gutter. A viewport clipping directly to the
    # window surface cannot be mistaken for the edge of a complete card.
    inset = (right - left) // 8
    start, stop = (left + inset) * 3, (right - inset) * 3
    surface = bytes.fromhex("f5f7f8" if appearance == 1 else "1b2227")
    plot = bytes.fromhex("ffffff" if appearance == 1 else "161d21")
    size = (stop - start) // 3
    for bottom in range(caption_top, min(len(pixels) // stride - 1, caption_top + 96)):
        row = pixels[bottom * stride + start:bottom * stride + stop]
        if row == row[:3] * size and row[:3] not in (surface, plot):
            if pixels[(bottom + 1) * stride + start:(bottom + 1) * stride + stop] == surface * size:
                break
    else:
        raise ValueError(f"missing chart bottom below cursor at {caption_top}")

    # Expand along this edge to see even a two-letter unit at the
    # very start of a fourth line, without borrowing an adjacent card.
    edge = pixels[bottom * stride:(bottom + 1) * stride]
    while start >= 3 and edge[start - 3:start] == row[:3]:
        start -= 3
    while stop < stride and edge[stop:stop + 3] == row[:3]:
        stop += 3
    bands = []
    for y in range(caption_top, bottom):
        row = pixels[y * stride + start:y * stride + stop]
        # Include the observed green and the accent text in both themes.
        if (min(row[::3]) < 115 if appearance == 1 else max(row[1::3]) > 155):
            # Accents can be separated from their base by a clear scanline.
            if not bands or y > bands[-1][-1] + 2:
                bands.append([])
            bands[-1].append(y)
    # The 13px font at 1x fits in 16 scanlines including accents. A
    # vertically centred latency can otherwise bridge two wrapped lines.
    if len(bands) != 3 or any(len(rows) < 6 or rows[-1] - rows[0] >= 16 for rows in bands):
        raise ValueError(f"clipped or wrapped chart statistics at {caption_top}")


def validate_monitor_viewport(pixels, width, height, appearance, *, side_panel=False, menu_open=None,
                              check_statistics=False):
    """Check the rendered paused panels, independent of OS font metrics.

    The known fixture has four non-empty panels and the cursor three slots
    back. Look for actual vertical cursors in the plot, away from sidebars.
    A nonuniform screenshot can still contain only menus or cut off the last
    caption. Use WorkbenchTheme plot, warning and accent colors at 1x.
    """
    plot, cursor, caption = {
        1: (bytes.fromhex("ffffff"), bytes.fromhex("87551d"), bytes.fromhex("166675")),
        2: (bytes.fromhex("161d21"), bytes.fromhex("f2bf75"), bytes.fromhex("79cad2")),
    }[appearance]
    grid = bytes.fromhex("82939b" if appearance == 1 else "61747d")
    # The dashed crosshair and the selected value replace plot pixels.
    # Neither may contribute to the vertical cursor span itself.
    foreground = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")
    frame = bytes.fromhex("637c87" if appearance == 1 else "829aa4")
    # A one-pixel centre guide between scanlines covers half of each
    # adjoining pixel. Only accept that exact blend on the chart surface.
    # The software renderer premultiplies both channels before adding.
    half_grid = bytes(ink * 127 // 255 + bg * 128 // 255 for ink, bg in zip(grid, plot))
    # A readings or adapter panel narrows the cards. Count all four line colors
    # and the bands denoting missing samples on the plotting surface.
    green, red, gap = (
        bytes.fromhex(value) for value in (
            ("24613d", "a43838", "efe9e1") if appearance == 1
            else ("8dd4ab", "f2a5a4", "32312b")
        )
    )
    stride = width * 3
    if len(pixels) != stride * height:
        raise ValueError("invalid monitor image size")
    # Each supported layout shows a complete first plot in the right column.
    # The wide layout also shows both bottom panels. Ignore the menu and
    # combo boxes by requiring a long vertical cursor inside the plot area.
    # A pending operation keeps the session controls visible even when
    # both sidebar panels are closed. Only open panels shift the charts.
    narrow_cards = side_panel and menu_open is not False and width >= 1400
    if width < 1400:
        # The summary is 270 px wide. The caption starts just after it
        # when closing the 196 / 220 px navigation column.
        columns = ((0.295 if menu_open is False else 0.495, 0.98),)
    elif narrow_cards:
        # Read the entire first card up to the gutter, including the
        # extra width used when the navigation has icons. The columns
        # remain disjoint. Both must still contain two separate cursors.
        columns = ((0.355, 0.68), (0.68, 0.98))
    elif menu_open:
        # Only the main menu precedes the two columns in an idle session.
        columns = ((0.16, 0.555), (0.585, 0.98))
    else:
        columns = ((0.01, 0.485), (0.5, 0.98))
    expected = 1 if width < 1400 else 2
    for start, end in columns:
        left, right = int(width * start) * 3, int(width * end) * 3
        columns_by_x = {}
        for y in range(height):
            row = pixels[y * stride + left:y * stride + right]
            if cursor not in row:
                continue
            # A horizontal temperature segment replaces several background
            # rows in a narrow chart. It can coincide with a grid line.
            painted = row.count(plot)
            if narrow_cards:
                painted += sum(
                    row.count(color) for color in (caption, grid, half_grid, cursor, green, red, gap, foreground, frame)
                )
            if painted < width // 4:
                continue
            # A sloping amber series can cross every row. Only a cursor
            # stays in one column through a complete data area.
            x = row.find(cursor)
            while x >= 0:
                if x % 3 == 0:
                    runs = columns_by_x.setdefault(x, [])
                    # The grid strokes can each replace two rows.
                    if not runs or y > runs[-1][1] + 3:
                        runs.append([y, y])
                    runs[-1][1] = y
                x = row.find(cursor, x + 1)
        # Adjacent columns of the same cursor count as one chart.
        visible = []
        strokes = sorted((a, b) for runs in columns_by_x.values() for a, b in runs if b - a >= 65)
        for top, bottom in strokes:
            if visible and top <= visible[-1][1]:
                visible[-1][1] = max(visible[-1][1], bottom)
            else:
                visible.append([top, bottom])
        if len(visible) < expected:
            raise ValueError(f"missing monitor chart: {width}x{height}, {visible}")
        for _, bottom in visible[:expected]:
            # Only the cursor caption uses accent ink below the plot. A
            # graph can still be fully visible with only 1–2px of its text.
            ink_rows = [
                y for y in range(bottom + 30, min(height, bottom + 96))
                if caption in pixels[y * stride + left:y * stride + right]
            ]
            if len(ink_rows) < 6:
                raise ValueError(f"clipped cursor caption: {width}x{height}, row {bottom}")
            if check_statistics:
                validate_card_statistics(pixels, width, appearance, left // 3, right // 3, ink_rows[0])


def comparison_ink_rows(strip, appearance, left, right, start, stop):
    """Count text rows, including anti-aliased glyphs with no solid foreground pixels."""
    rows = 0
    for y in range(start, stop):
        red = strip(y, left, right)[::3]
        if (min(red) < 105 if appearance == 1 else max(red) > 150):
            rows += 1
    return rows


def lane_colors(appearance):
    return tuple(map(bytes.fromhex, {
        1: ("ffffff", "166675", "87551d", "24613d", "a43838", "5145ac", "92237f"),
        2: ("161d21", "79cad2", "f2bf75", "8dd4ab", "f2a5a4", "b7adff", "f1a2e8"),
    }[appearance]))


def validate_cards(pixels, width, height, appearance, fixture, panels):
    """Check individual card frames, measured strokes, gap marks and the row of actions."""
    order = {
        "monitor-session-cards": (3, 1, 2, 4, 5, 6),
        "playback-cards": (2, 3),
        "playback-session-cards": (1, 2, 3, 4, 5, 6),
        "playback-connected-cards": (1, 2, 3, 4, 5, 6),
    }.get(fixture)
    if order is None or len(pixels) != width * height * 3:
        raise ValueError("invalid card image")
    plot, *colors = lane_colors(appearance)
    border = bytes.fromhex("6f828b" if appearance == 1 else "71818a")
    frames = []
    for edge in (border, colors[0]):
        starts = {}
        # Rounded corners leave a continuous horizontal edge, unlike axis labels.
        for match in re.finditer(b"(?:" + re.escape(edge) + b"){246,}", pixels):
            if match.start() % 3:
                continue
            y, x = divmod(match.start() // 3, width)
            right = x + (match.end() - match.start()) // 3
            if y < 175 or right > width or right - x > width - 12:
                continue
            top = starts.get((x, right))
            if top is not None and 185 <= y - top <= 285:
                if not any(abs(x - left) < 6 and abs(y - bottom) < 3 for _, left, _, bottom in frames):
                    frames.append((top, x, right, y))
            starts[(x, right)] = y
    if width == 1440 or fixture == "playback-cards":
        required = len(order)
    elif fixture == "playback-connected-cards" or (fixture == "monitor-session-cards" and panels == "open"):
        required = 1
    elif width == 960 and panels == "closed" and fixture == "playback-session-cards":
        required = 3
    else:
        required = 2
    if not required <= len(frames) <= len(order):
        raise ValueError(f"incomplete card row in {fixture} at {width}: {frames}")

    def strip(y, left, right):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    # The priority border is two pixels wide. Its centre shares the row baseline.
    frames.sort(key=lambda frame: (frame[0] + frame[3], frame[1]))
    for key, (top, left, right, bottom) in zip(order, frames):
        ink = colors[key - 1]
        rows = [strip(y, left + 6, right - 6) for y in range(top + 80, bottom - 70)]
        line = b"".join(rows)
        if line.count(ink) < (right - left) // 3:
            raise ValueError(f"missing trajectory for card {key} in {fixture}")
        if key == 3:
            # At 12 s the latest request for this ECU has no response. A
            # terminal gap must remain visible as well as an internal gap.
            marks = sum(row.count(colors[1] * 6) for row in rows[-6:])
            if marks < (4 if fixture == "monitor-session-cards" else 2):
                raise ValueError(f"missing card gap marks in {fixture}")
        # Read the value itself, away from the timestamp. A missing reply
        # uses the warning colour, whose light-theme red channel is 135.
        text = (strip(y, left + 5, (left + right) // 2) for y in range(top + 47, top + 77))
        if sum((min(row[1::3]) < 115 if appearance == 1 else max(row[1::3]) > 150) for row in text) < 6:
            raise ValueError(f"missing reading for card {key}")
        if comparison_ink_rows(strip, appearance, left + 5, right - 5, bottom - 68, bottom - 45) < 6:
            raise ValueError(f"missing statistics for card {key}")
        if line.count(plot) < (right - left) * 6:
            raise ValueError(f"empty plot area for card {key}")
        # Hold and priority can be filled. Chart is always outlined.
        third = (right - left) // 4
        if comparison_ink_rows(strip, appearance, right - third, right - 9, bottom - 35, bottom - 14) < 6:
            raise ValueError(f"missing chart action for card {key}")


def validate_file_map(pixels, width, height, appearance, fixture):
    """Confirm six full traces, two breaks, a movable cursor and a distinct paused clock."""
    if len(pixels) != width * height * 3 or fixture not in ("playback-map", "playback-session-map"):
        raise ValueError("invalid file map image")
    plot, *colors = lane_colors(appearance)
    cursor = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")

    def strip(y, left=0, right=width):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    # The connection buttons can have the same background as the plot.
    # Find one continuous stack. Translated labels can cover the middle
    # of a row but the plot margins must continue through the text.
    spans = []
    for y in range(height):
        line = strip(y)
        if line.count(plot) <= width * 0.52:
            continue
        if spans and y - spans[-1][-1] > 3:
            left = line.find(plot) // 3
            right = line.rfind(plot) // 3
            if any(strip(row, left, left + 1) != plot or strip(row, right, right + 1) != plot
                   for row in range(spans[-1][-1] + 1, y)):
                spans.append([])
        if not spans:
            spans.append([])
        spans[-1].append(y)
    candidates = [span for span in spans if len(span) >= height * 0.41]
    if len(candidates) != 1 or candidates[0][-1] < height - 108:
        raise ValueError("file map did not fill the available workspace")
    rows = candidates[0]
    pitch = (rows[-1] - rows[0] + 1) / 6

    def ruler(color):
        columns = [0] * width
        for y in rows:
            row = strip(y)
            pos = row.find(color)
            while pos >= 0:
                if pos % 3 == 0:
                    columns[pos // 3] += 1
                pos = row.find(color, pos + 3)
        peak = max(columns)
        return columns.index(peak), peak / len(rows)

    # Locate time in the actual chart, independent of OS font metrics.
    mark, solid = ruler(cursor)
    paused, dashed = ruler(colors[4])
    if solid < 0.60 or not 0.32 <= dashed <= 0.72:
        raise ValueError("expected separate solid and dashed file rulers")
    selected = 12 if fixture == "playback-session-map" else 34
    step = (paused - mark) / (42 - selected)
    start = mark - step * selected
    end = start + step * 56
    if start < 124 or end >= width or end - start < width * 0.30:
        raise ValueError("invalid time span on file map")

    def band(index):
        top = rows[0] + round(index * pitch)
        return range(top, min(height, top + round(pitch)))

    for index, ink in enumerate(colors):
        fragments = [strip(y, round(start), round(end)) for y in band(index)]
        if sum(row.count(ink) for row in fragments) < (end - start) / 4:
            raise ValueError(f"missing file trace {index + 1}")

    # Neither the value at zero nor the second ECU's absence can be
    # inferred from the shape of the first speed trace.
    warning, green = colors[1:3]
    label = warning if selected == 12 else green
    if not any(label in strip(y, max(0, round(start) - 240), round(start) - 12) for y in band(2)):
        raise ValueError("missing ECU status on file map")
    for centre in (12, 44):
        x = round(start + step * centre)
        span = [strip(y, x - 5, x + 6) for y in band(2)]
        if not any(warning in row for row in span) or any(green in row for row in span):
            raise ValueError(f"missing or bridged file gap at {centre} s")
    if comparison_ink_rows(strip, appearance, round(end) - 45, min(width, round(end) + 32),
                           rows[-1] + 4, min(height, rows[-1] + 26)) < 6:
        raise ValueError("clipped file time scale")


def validate_focused_file_map(pixels, width, height, appearance):
    """The measured mean of 27 real readings must line up with its dashed guide."""
    if len(pixels) != width * height * 3:
        raise ValueError("invalid focused file map image")
    green = lane_colors(appearance)[3]
    ink = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")
    stride = width * 3

    def fragment(y, left, right=width):
        return pixels[y * stride + left * 3:y * stride + right * 3]

    # The guide is the only long series of 5 px dashes in the chart.
    left = width * 52 // 100
    right = width * 80 // 100
    lines = [y for y in range(height // 3, height - 90)
             if fragment(y, left, right).count(ink * 4) > width // 80]
    if len(lines) != 1:
        raise ValueError("missing or repeated file mean guide")
    axis = width * 87 // 100
    line = lines[0]
    rows = [y for y in range(line - 28, line + 29) if green in fragment(y, axis)]
    if not rows or rows[-1] - rows[0] < 16 or abs(rows[0] + rows[-1] - 2 * line) > 8:
        raise ValueError("misaligned or clipped file mean")
    # On a tall chart a steep crossing can have just one solid pixel
    # per scanline. Require the actual intersection and both slopes.
    for offset, stop, minimum in ((-24, -3, 12), (-3, 4, 4), (4, 25, 12)):
        if sum(fragment(line + y, left, right).count(green) for y in range(offset, stop)) < minimum:
            raise ValueError("missing isolated speed trace")


def validate_inspected_interval(pixels, width, height, appearance):
    """Check a clipped gap and the actual second-ECU trace, not just its key."""
    if len(pixels) != width * height * 3:
        raise ValueError("invalid inspected interval image size")
    _, _, warning, green, _, reference, _ = lane_colors(appearance)
    cursor = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")

    def strip(y, left, right):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    # The vertical A ruler is the only uninterrupted violet stroke.
    # This locates the plot independently of sidebar visibility, OS
    # fonts, and the number of rows needed by the toolbar.
    runs = {}
    longest = (0, 0, 0)
    for y in range(height // 3, height):
        line = strip(y, 0, width)
        x = line.find(reference)
        while x >= 0:
            if x % 3 == 0:
                start, previous = runs.get(x, (y, y))
                # The horizontal mean rule can cross two pixel rows.
                if previous < y - 3:
                    start = y
                runs[x] = start, y
                longest = max(longest, (y + 1 - start, x // 3, start))
            x = line.find(reference, x + 1)

    size, left, top = longest
    if size < 34 or top + size + 38 >= height:
        raise ValueError("missing interval reference or clipped chart")
    # Locate the other endpoint with tolerance for the last sample
    # marker drawn on that ruler.
    right = -1
    for x in range(width - 1, left + width // 4, -1):
        if sum(strip(y, x, x + 1) == cursor for y in range(top, top + size)) >= size - 12:
            right = x
            break
    if right <= left:
        raise ValueError("missing interval cursor")
    span = right - left
    bottom = top + size

    # A missing 12 s response between 10 and 14 s occupies only the
    # visible 12-14 s part. The plot must not invent a sample there.
    gap_end = left + round(span / 15)
    # Leave the 11 px square extremum marker and its antialiasing outside the check.
    blank = [strip(y, left + 4, gap_end - 8) for y in range(top, bottom)]
    if not any(warning in row for row in blank[-5:]) or any(green in row for row in blank):
        raise ValueError("missing or bridged interval gap")

    # Known observations at 14, 22, 28, 34 and 42 s. Scaling must use
    # the selected sensor's own 0..58 km/h range, with a 5% inset.
    for time_s, value in ((14, 58), (22, 37), (28, 14), (34, 0), (42, 39)):
        x = left + round(span * (time_s - 12) / 30)
        y = top + round(size * (0.95 - 0.9 * value / 58))
        if not any(green in strip(line, x - 5, x + 6) for line in range(y - 5, y + 6)):
            raise ValueError(f"missing inspected observation at {time_s} s")

    if size >= 92:
        # Tall views also show a scale outside the cursor. Require both
        # extreme labels, and the highlighted mean between them.
        if right + 40 > width:
            raise ValueError("missing inspected scale gutter")
        for value in (58, 25.267, 0):
            y = top + round(size * (0.95 - 0.9 * value / 58))
            if value == 25.267:
                # The mean uses series ink. Its red channel in dark
                # mode is 141, below the neutral text threshold. Read
                # the green digits below the caption in either palette.
                rows = 0
                for pos in range(y, y + 16):
                    line = strip(pos, right + 5, width - 18)
                    if any(g - r > 32 and g - b > 15 for r, g, b in zip(line[::3], line[1::3], line[2::3])):
                        rows += 1
            else:
                rows = comparison_ink_rows(strip, appearance, right + 5, width - 18, y - 13, y + 14)
            if rows < 6:
                raise ValueError(f"missing inspected scale label {value}")


def validate_interval_table(pixels, width, height, appearance, panels):
    """Read the six colored means, and the gap count of the second ECU."""
    if len(pixels) != width * height * 3:
        raise ValueError("invalid interval image size")

    def strip(y, left, right):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    # Work up from throttle (last row) to avoid mistaking the primary
    # action above the table for the first value. The numbers are right-
    # aligned. Neither the legend nor the series keys enter this region.
    _, *colors = lane_colors(appearance)
    bottom = height
    positions = []
    for index in reversed(range(len(colors))):
        rows = []
        for y in reversed(range(height * 44 // 100, bottom)):
            line = strip(y, width * 65 // 100, width * 9 // 10)
            # The focused row's border uses the first series ink across
            # the entire strip. A numeric reading always leaves margins.
            if colors[index] in line and line != colors[index] * (len(line) // 3):
                rows.append(y)
            elif rows and rows[-1] - y > 3:
                break
        if len(rows) < 5:
            raise ValueError(f"missing interval mean {index + 1}")
        center = (rows[0] + rows[-1]) // 2
        if positions and center > positions[-1] - 22:
            raise ValueError("overlapping interval readings")
        # The single amber digit may be antialiased along its entire
        # stem. Both palettes have a red-blue difference over 100 in
        # this ink and a non-positive difference in normal numerals.
        warning = 0
        for y in range(center - 7, center + 8):
            line = strip(y, width - 58, width - 14)
            if any(r - b > 50 for r, b in zip(line[::3], line[2::3])):
                warning += 1
        if (warning >= 6) != (index == 2):
            raise ValueError(f"wrong interval gap marker {index + 1}")
        if index != 2 and comparison_ink_rows(strip, appearance, width - 58, width - 14, center - 7, center + 8) < 6:
            raise ValueError(f"clipped gap count {index + 1}")
        bottom = rows[-1]
        positions.append(center)

    if panels == "open" and (width, height) == (960, 540):
        # The icon sidebar takes another 24 px. Locate the right edge
        # of each ordinal in the actual frame, then require full-height
        # digits beyond "CAN 7E8". An ellipsis has ink on only two rows.
        for index, center in enumerate(reversed(positions)):
            start, end = center - 7, center + 8
            xs = [
                x for x in range(width * 46 // 100, width * 58 // 100)
                if sum(strip(y, x, x + 1) == colors[index] for y in range(start, end)) >= 12
            ]
            if not xs or comparison_ink_rows(strip, appearance, xs[-1] + 71, xs[-1] + 98, start, end) < 6:
                raise ValueError(f"missing interval PID {index + 1}")
        # At minimum width the three values and two counters have fixed
        # widths. The unit heading ends directly over the RPM column.
        heading = 2 * positions[-1] - positions[-2]
        if comparison_ink_rows(strip, appearance, width - 310, width - 293, heading - 7, heading + 8) < 6:
            raise ValueError("clipped interval unit heading")


def validate_lane_viewport(pixels, width, height, appearance, fixture, scale=1.0):
    """Require a separate visible trace for each key and the final time tick."""
    plot, *colors = lane_colors(appearance)
    if scale not in (1.0, 1.25, 1.5, 2.0) or len(pixels) != width * height * 3:
        raise ValueError("invalid lane image size or scale")

    def strip(y, left, right):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    # Sample the chart interior, excluding the keys and the scrollbar.
    # A single colored cursor marker must not count as a visible trace.
    interior = [strip(y, width * 71 // 100, width * 95 // 100) for y in range(height)]
    # A pinned selection intentionally tints part of the plot. Require
    # the same amount of painted area, counting that tint only for pins.
    fills = [plot]
    if fixture.endswith("-pin"):
        fills.append(bytes.fromhex("e7eef0" if appearance == 1 else "242e34"))
    bottom = next((y for y in reversed(range(height // 2, height))
                   if sum(interior[y].count(fill) for fill in fills) > width * 0.15), None)
    if bottom is None:
        raise ValueError(f"missing lane area: {fixture}")
    last = -1
    count = 5 if fixture == "monitor-lanes" else 6
    for number, color in enumerate(colors[:count], start=1):
        # The median by painted pixel is insensitive to an occasional
        # warning dash in another lane or a control in the same color.
        weights = [(y, interior[y].count(color)) for y in range(height * 3 // 10, bottom)]
        total = sum(weight for _, weight in weights)
        if total < width // 10:
            raise ValueError(f"missing trace {number}: {fixture}")
        remaining = (total + 1) // 2
        for y, weight in weights:
            remaining -= weight
            if remaining <= 0:
                if y < last + round(16 * scale):
                    raise ValueError(f"overlapping trace {number}: {fixture}")
                last = y
                break
    # The renderer reports physical pixels. Locate the tick and require
    # a full label at the same logical distance from the plot at every DPI.
    rows = comparison_ink_rows(
        strip, appearance, width - round(110 * scale), width - round(16 * scale),
        bottom + round(5 * scale), min(height, bottom + round(30 * scale)),
    )
    if rows < 6 * scale:
        raise ValueError(f"clipped lane time axis: {fixture}")


def validate_time_pin(pixels, width, height, appearance, fixture, panels):
    """Check both rulers and the key against the six visible traces."""
    reference, cursor, reading = map(bytes.fromhex, {
        1: ("5145ac", "25323a", "166675"),
        2: ("b7adff", "e5edf0", "79cad2"),
    }[appearance])
    if len(pixels) != width * height * 3:
        raise ValueError("invalid pinned image size")

    # Count painted pixels per column. A button or a single marker cannot
    # stand in for the two rulers, which extend through all six traces.
    def column(ink, start, end, minimum):
        counts = [0] * width
        for y in range(height // 4, height):
            left = y * width * 3
            offset = left + start * 3
            stop = left + end * 3
            while (offset := pixels.find(ink, offset, stop)) != -1:
                if offset % 3 == 0:
                    counts[(offset - left) // 3] += 1
                offset += 3
        x = max(range(start, end), key=counts.__getitem__)
        if counts[x] < minimum:
            raise ValueError(f"missing time ruler: {fixture}")
        return x

    # A at 12 s, cursor at 42 s. Playback stops at the cursor. The live
    # snapshot also includes readings up to 56 s.
    first = column(reference, width // 3, width * 4 // 5, 135)
    second = column(cursor, width * 2 // 3, width, 90)
    if second - first < width // 8:
        raise ValueError(f"misplaced time reference: {fixture}")
    tint = bytes.fromhex("e7eef0" if appearance == 1 else "242e34")
    selected = 0
    for y in range(height // 4, height):
        start = (y * width + first + 2) * 3
        stop = (y * width + second - 2) * 3
        if pixels[start:stop].count(tint) >= (second - first) // 2:
            selected += 1
    if selected < 90:
        raise ValueError(f"missing selected interval: {fixture}")
    if fixture == "monitor-session-pin" and panels == "closed" and (width, height) == (960, 540):
        # The six cursor readings must be alongside the plot above the
        # axis, even when both side panels are closed.
        bands = []
        for y in range(height // 2, height - 24):
            if pixels[(y * width + 60) * 3:(y * width + 380) * 3].count(reading) < 2:
                continue
            if not bands or y - bands[-1][-1] > 4:
                bands.append([])
            bands[-1].append(y)
        if sum(len(band) >= 5 for band in bands) != 6:
            raise ValueError("missing compact lane readings")


def validate_monitor_key(pixels, width, height, appearance, fixture):
    """Require the last key and its value below a full-width plot, not on it."""
    if (width, height) != (960, 540) or len(pixels) != width * height * 3:
        raise ValueError("invalid compact monitor size")
    plot, accent, fifth, sixth, warning = map(bytes.fromhex, {
        1: ("ffffff", "166675", "5145ac", "92237f", "87551d"),
        2: ("161d21", "79cad2", "b7adff", "f1a2e8", "f2bf75"),
    }[appearance])

    def strip(y, left, right):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    rows = [y for y in range(165, height) if strip(y, 15, 931).count(plot) > 660]
    if len(rows) < 70:
        raise ValueError(f"missing full width plot: {fixture}")
    bottom = rows[-1]
    # Require both end ticks between the plot and the first row of keys.
    for left, right in ((15, 95), (825, 930)):
        if comparison_ink_rows(strip, appearance, left, right, bottom + 6, min(height, bottom + 30)) < 6:
            raise ValueError(f"missing live comparison scale: {fixture}")

    six = fixture.startswith("monitor-session-")
    left = 617 if six else 305
    key = sixth if six else fifth
    badge = [y for y in range(bottom + 30, height) if key in strip(y, left, left + 75)]
    if len(badge) < 10:
        raise ValueError(f"missing last live comparison key: {fixture}")
    # The second speed source has no value at 12 s. Keep both that
    # warning in the first row and a real value for the last trace.
    if sum(accent in strip(y, left + 155, left + 305)
           for y in range(badge[0], min(height, badge[-1] + 30))) < 7:
        raise ValueError(f"missing last live comparison value: {fixture}")
    # The per-source limits occupy the line after the value. Do not
    # accept the top of a truncated line as a complete range.
    limits = comparison_ink_rows(
        strip, appearance, left + 47, left + 285, badge[-1] + 17, min(height, badge[-1] + 45)
    )
    if limits < 8:
        raise ValueError(f"clipped live comparison limits: {fixture}")
    if fixture == "monitor-cursor" and sum(
        warning in strip(y, 780, 931) for y in range(bottom + 30, badge[0])
    ) < 7:
        raise ValueError("missing no-sample label at 12 seconds")


def validate_comparison_viewport(pixels, width, height, appearance, fixture, menu_open=True):
    """Require the final value and scale, with and without the compact menu."""
    if (width, height) != (960, 540) or len(pixels) != width * height * 3:
        raise ValueError("invalid compact comparison size")
    if not menu_open and fixture in MONITOR_KEYS:
        validate_monitor_key(pixels, width, height, appearance, fixture)
        return
    # Keep both the 196 and 220 px navigation variants outside the plot.
    # The last numbered outline identifies the reading independently of
    # row height or wrapping. The isolated third series keeps its own key.
    plot, accent, fifth, sixth, third = {
        1: ("ffffff", "166675", "5145ac", "92237f", "24613d"),
        2: ("161d21", "79cad2", "b7adff", "f1a2e8", "8dd4ab"),
    }[appearance]
    key = bytes.fromhex({
        "monitor-compare": fifth,
        "monitor-cursor": fifth,
        "monitor-session-compare": sixth,
        "monitor-session-cursor": sixth,
        "playback-cursor": sixth,
        "playback-compare": sixth,
        "playback-session-compare": sixth,
        "playback-session-cursor": sixth,
        "playback-isolated": third,
    }[fixture])
    plot, accent = bytes.fromhex(plot), bytes.fromhex(accent)

    def strip(y, left, right):
        return pixels[(width * y + left) * 3:(width * y + right) * 3]

    key_area = (196, 275) if menu_open else (0, 76)
    value_area = (342, 485) if menu_open else (146, 278)
    badge = next((y for y in reversed(range(height)) if key in strip(y, *key_area)), None)
    if badge is None or sum(
        accent in strip(y, *value_area) for y in range(badge + 1, min(height, badge + 25))
    ) < 7:
        raise ValueError(f"clipped final comparison reading: {fixture}, key bottom {badge}")

    bottom = next((y for y in reversed(range(height // 2, height))
                   if strip(y, 510, 930).count(plot) > width // 4), None)
    if bottom is None or height - 1 - bottom < 25:
        raise ValueError(f"missing comparison plot or scale: {fixture}, plot bottom {bottom}")
    # Require ink underneath both halves of the chart, beyond its border.
    for left, right in ((510 if menu_open else 305, 696), (756, 930)):
        if comparison_ink_rows(strip, appearance, left, right, bottom + 6, min(height, bottom + 30)) < 6:
            raise ValueError(f"clipped comparison time scale: {fixture}, column {left}")


def validate_scale_guides(pixels, width, height, appearance):
    """At 1x the plain full-width chart must show three opaque scale guides."""
    stride = width * 3
    if width < 960 or height < 540 or len(pixels) != stride * height:
        raise ValueError("invalid scale image size")
    grid, tick = {
        1: (bytes.fromhex("82939b"), bytes.fromhex("25323a")),
        2: (bytes.fromhex("61747d"), bytes.fromhex("e5edf0")),
    }[appearance]
    guides = []
    for y in range(height):
        row = pixels[y * stride:(y + 1) * stride]
        # Allow crossings with the trace, gaps and vertical guides. A
        # translucent stroke split over two rows cannot satisfy this check.
        if row.count(grid) < width // 2:
            continue
        start = row.find(tick * 6 + grid)
        if start >= 0 and start % 3 == 0:
            guides.append((start, y))
    for (x1, top), (x2, middle), (x3, bottom) in zip(guides, guides[1:], guides[2:]):
        if x1 == x2 == x3 and middle - top >= 24 and abs(top + bottom - 2 * middle) <= 1:
            return bottom
    raise ValueError("missing, faint or misaligned scale guides")


def require_recorded_gap(pixels, width, bottom, appearance, centre):
    # The diagonals of 7 and × are antialiased. Even at the lightest
    # allowed edge in light mode the ink must contrast against white.
    ink = bytes.fromhex("774309" if appearance == 1 else "ffd598")
    columns = set()
    rows = 0
    for y in range(bottom + 12, bottom + 35):
        hits = 0
        for dx in range(-18, 19):
            start = 3 * (width * y + centre + dx)
            pixel = pixels[start:start + 3]
            if len(pixel) == 3 and all(abs(a - b) <= 22 for a, b in zip(pixel, ink)):
                columns.add(dx)
                hits += 1
        rows += hits >= 2
    if rows < 5 or not any(x <= -6 for x in columns) or not any(x >= 6 for x in columns):
        raise ValueError("Missing or faint recorded gap label")


def validate_gap_label(pixels, width, bottom, appearance, *, recorded=False):
    """Live has one central gap. Replay lacks both observations 3 and 7."""
    if recorded:
        # Full-width replay at 1x. The plot has 92/50 px outer insets
        # and a two percent margin at each end of the observation axis.
        for slot in (2, 6):
            centre = round(92 + (width - 142) * (0.02 + 0.96 * slot / 7))
            require_recorded_gap(pixels, width, bottom, appearance, centre)
        return
    centre = width // 2 + 21
    ink = bytes.fromhex("774309" if appearance == 1 else "ffd598")
    # Start below the base mark of the gap band. Require actual label strokes
    # on several rows so the band or a single horizontal dash cannot pass.
    start = bottom + 12
    hits = 0
    for y in range(start, start + 23):
        offset = 3 * (width * y + centre - 22)
        if pixels[offset:offset + 132].count(ink) >= 2:
            hits += 1
    if hits < 4:
        raise ValueError("Missing or faint gap label")


def validate_trend_cursor(pixels, width, height, appearance, recorded, reference=False, distribution=False):
    """Check the real 1× plot, including the distinction between a gap and a point."""
    stride = width * 3
    if len(pixels) != stride * height:
        raise ValueError("invalid trend image size")
    ink = bytes.fromhex("87551d" if appearance == 1 else "f2bf75")
    # Full-width snapshots have 70 px of outside padding/card edges and a
    # 64 px ordinate gutter plus 8 px at the right. The live gap is centred.
    # The fifth of eight file responses is 1/14 of the trace past the centre.
    centre = width / 2 + 21
    expected = round(centre + (0.96 * (width - 142) / 14 if recorded else 0))
    columns = range(expected - 10, expected + 11)
    lines = {
        x: [y for y in range(height) if pixels[y * stride + x * 3:y * stride + x * 3 + 3] == ink]
        for x in columns
    }
    column = max(lines, key=lambda x: len(lines[x]))
    ys = lines[column]
    if len(ys) < 100:
        raise ValueError("missing trend cursor at the selected response")
    # An observed sample has a 12 px ring. The gap has only a vertical
    # guide plus a short dash at the foot of the chart, outside this band.
    start, end = ys[0], ys[-1]
    if len(ys) < 0.9 * (end - start):
        raise ValueError("interrupted trend cursor")
    ring = [
        y for y in range(start + 3, end - 7)
        if pixels[y * stride + (column - 7) * 3:y * stride + (column + 8) * 3].count(ink) >= 5
    ]
    # The recorded reading is 50 on a 0–60 scale with a small plot inset.
    if recorded and not any(abs((y - start) / (end - start) - 0.2212) < 0.04 for y in ring):
        raise ValueError("missing marker at the measured value")
    if distribution:
        # Median 36.5 on the 0–60 axis, across four of seven slot widths.
        violet = bytes.fromhex("5145ac" if appearance == 1 else "b7adff")
        span = round(0.96 * (width - 142) * 4 / 7)
        if not any(
            pixels[y * stride + (column - span) * 3:y * stride + column * 3].count(violet) > span * 0.45
            for y in range(start, end)
            if abs((y - start) / (end - start) - 0.41) < 0.04
        ):
            raise ValueError("missing median across the selected interval")
    if reference:
        # A is the second of eight recorded responses. Measure its own
        # vertical rule separately from the orange inspection cursor.
        accent = bytes.fromhex("166675" if appearance == 1 else "79cad2")
        anchor = round(centre - 0.96 * (width - 142) * 2.5 / 7)
        if not any(
            sum(pixels[y * stride + x * 3:y * stride + x * 3 + 3] == accent
                for y in range(start, end)) >= 0.8 * (end - start)
            for x in range(anchor - 10, anchor + 11)
        ):
            raise ValueError("missing reference at the second recorded response")
        # 42, gap, 31, 50. The minimum belongs to response four,
        # not to the gap. Its badge sits just below the point.
        x_min = round(centre - 0.96 * (width - 142) / 14)
        y_min = round(start + 0.486 * (end - start))
        badge = bytes.fromhex("25323a" if appearance == 1 else "e5edf0")
        if sum(
            pixels[y * stride + (x_min - 40) * 3:y * stride + (x_min + 40) * 3].count(badge) >= 38
            for y in range(y_min + 5, min(height, y_min + 28))
        ) < 5:
            raise ValueError("missing interval minimum at the fourth response")
        # (42 + 31 + 50) / 3 = 41. On the padded 0–60 axis this sits
        # 34.67% down the plot. A zero substituted for the gap moves it.
        mean = bytes.fromhex("24613d" if appearance == 1 else "8dd4ab")
        ordinate = round(start + 0.3467 * (end - start))
        span = column - anchor
        if not any(
            pixels[y * stride + anchor * 3:y * stride + column * 3].count(mean) > span * 0.35
            and pixels[y * stride + column * 3:(y + 1) * stride].count(mean) < span * 0.05
            for y in range(ordinate - 4, ordinate + 5)
        ):
            raise ValueError("missing or unbounded selection mean")

    if not recorded and ring:
        raise ValueError("unexpected marker over missing live sample")


def validate_trend_overview(pixels, width, height, appearance, recorded):
    """Check the 1x overview frame and the selection against the original sample indices."""
    stride = width * 3
    if len(pixels) != stride * height:
        raise ValueError("invalid overview image size")
    grid = bytes.fromhex("82939b" if appearance == 1 else "61747d")
    selection = bytes.fromhex("5145ac" if appearance == 1 else "b7adff")
    # File: #5 back to #2 of 8. Live: #2 to #4 of 5 across a gap.
    count, end = (8, 5) if recorded else (5, 4)
    for y in range(height - 35):
        row = pixels[y * stride:(y + 1) * stride]
        left = row.find(grid * 144)
        if left <= stride // 2 or left % 3:
            continue
        right = left + 144 * 3
        while row[right:right + 3] == grid:
            right += 3
        base = (y + 35) * stride
        if row[left:right] != pixels[base + left:base + right]:
            continue
        inner = (right - left) // 3 - 8
        step = 0.96 * inner / (count - 1)
        first = 4 + 0.02 * inner + step
        last = first + (end - 2) * step
        for line in range(y + 1, y + 4):
            strip = pixels[line * stride + left:line * stride + right]
            start = strip.find(selection)
            if start < 0 or start % 3:
                continue
            length = strip.count(selection)
            if (abs(start / 3 - first) <= 3 and abs(start / 3 + length - last) <= 3
                    and selection * length in strip):
                return
    raise ValueError("missing, clipped or misplaced zoom overview")


def convert_ppm(source, target, expected_width, expected_height, *, monitor_theme=None, side_panel=False,
                menu_open=None, comparison=None, expanded=None, trend=None, pair_theme=None, file_peak=False,
                lanes=None, overview=None, time_pin=None, interval=None, inspected=None, file_map=None, focused_map=None,
                cards=None, custom_statistics=None, custom_histogram=None, gap_inspection=None,
                custom_anchor=None, scale_guides=None, gap_label=None, custom_scale=None):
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
    if custom_scale is not None:
        validate_custom_scale(pixels, width, height, custom_scale)
    if scale_guides is not None:
        bottom = validate_scale_guides(pixels, width, height, scale_guides)
        if gap_label:
            validate_gap_label(pixels, width, bottom, scale_guides, recorded=gap_label == "recorded-chart")
    if custom_anchor is not None:
        validate_custom_anchor(pixels, width, height, custom_anchor)
    if gap_inspection is not None:
        validate_gap_inspection(pixels, width, height, gap_inspection)
    if custom_histogram is not None:
        geometry = validate_custom_histogram(pixels, width, height, custom_histogram)
        validate_band_attempts(pixels, width, height, custom_histogram, geometry)
    if custom_statistics is not None:
        validate_custom_statistics(pixels, width, height, custom_statistics)
    if monitor_theme is not None:
        validate_monitor_viewport(
            pixels, width, height, monitor_theme, side_panel=side_panel, menu_open=menu_open,
            check_statistics=True,
        )
    if lanes is not None:
        validate_lane_viewport(pixels, width, height, *lanes)
    if time_pin is not None:
        validate_time_pin(pixels, width, height, *time_pin)
    if interval is not None:
        validate_interval_table(pixels, width, height, *interval)
    if cards is not None:
        validate_cards(pixels, width, height, *cards)
    if focused_map is not None:
        validate_focused_file_map(pixels, width, height, focused_map)
    if file_map is not None:
        validate_file_map(pixels, width, height, *file_map)
    if inspected is not None:
        validate_inspected_interval(pixels, width, height, inspected)
    if comparison is not None:
        validate_comparison_viewport(pixels, width, height, *comparison)
    if expanded is not None:
        validate_expanded_viewport(pixels, width, height, *expanded)
    if pair_theme is not None:
        validate_pair_viewport(pixels, width, height, pair_theme, recorded_peak=file_peak)
        if file_peak:
            validate_file_peak(pixels, pair_theme)
    if trend is not None:
        validate_trend_cursor(pixels, width, height, *trend)
    if overview is not None:
        validate_trend_overview(pixels, width, height, *overview)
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
        cases(), monitor_cases(), session_monitor_cases(), playback_cases(), comparison_cases(),
        timeline_session_cases(), compact_timeline_cases(), monitor_key_cases(), local_workspace_cases(),
        expanded_sidebar_cases(), trend_inspection_cases(), wide_chart_cases(), recorded_pair_cases(),
        collapsed_pending_cases(), desktop_grid_cases(), lane_cases(), scaled_lane_cases(), pinned_lane_cases(),
        interval_cases(), inspected_interval_cases(), file_map_cases(), focused_file_map_cases(),
        connected_file_map_cases(), card_cases(), recording_picker_cases(), custom_history_cases(),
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
        digest = convert_ppm(
            ppm, png, physical_width, physical_height,
            monitor_theme=appearance if fixture in (
                "monitor-export", "playback-panels", "playback-connected", "playback-session",
                "playback-session-pending",
                "monitor-session-running", "monitor-session-pending", "monitor-session-export",
            ) else None,
            side_panel=fixture in ("monitor-export", "playback-connected", "playback-session-pending")
            or fixture.startswith("monitor-session-"),
            menu_open=panels == "open",
            trend=(appearance, page == 5, fixture == "recorded-chart-reference",
                   fixture == "recorded-chart-distribution") if fixture in (
                "chart-cursor", "recorded-chart-cursor", "recorded-chart-reference", "recorded-chart-distribution",
            ) else None,
            scale_guides=appearance if fixture in ("chart", "recorded-chart") else None,
            gap_label=fixture if fixture in ("chart", "recorded-chart") else None,
            overview=(appearance, page == 5) if fixture in ("chart-zoom", "recorded-chart-zoom") else None,
            custom_scale=appearance if fixture == "custom-history" else None,
            custom_anchor=appearance if fixture == "custom-anchor" else None,
            gap_inspection=appearance if fixture == "custom-gaps" else None,
            custom_histogram=appearance if fixture == "custom-histogram" else None,
            custom_statistics=appearance if fixture == "custom-statistics" else None,
            expanded=expanded_checks(fixture, panels, appearance),
            lanes=(appearance, fixture, actual_scale) if fixture.endswith(("-lanes", "-lanes-wide", "-pin")) else None,
            time_pin=(appearance, fixture, panels) if fixture.endswith("-pin") else None,
            interval=(appearance, panels) if fixture.endswith("-interval") else None,
            file_map=(appearance, fixture) if fixture in ("playback-map", "playback-session-map") else None,
            cards=(appearance, fixture, panels) if fixture.endswith("-cards") else None,
            focused_map=appearance if fixture == "playback-session-map-detail" else None,
            inspected=appearance if fixture.endswith("-inspect") else None,
            file_peak=fixture == "playback-ecu" and panels == "open" and (width, height, scale) == (960, 540, 1.0),
            pair_theme=appearance if fixture == "playback-ecu" or (
                fixture in ("monitor-ecu", "monitor-ecu-wide") and panels == "open"
            ) else None,
            comparison=(appearance, fixture, panels == "open") if (width, height, scale) == (960, 540, 1.0)
            and fixture in (*COMPARISON_FIXTURES, *MONITOR_KEYS, "playback-compare", "playback-session-compare",
                            "playback-session-cursor")
            else None,
        )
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
