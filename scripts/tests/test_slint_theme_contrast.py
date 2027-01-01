"""Guard explicit Slint theme color pairs against contrast regressions."""
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
THEME_PATH = ROOT / "experiments/slint-preview/ui/workbench-theme.slint"
PROPERTY = re.compile(r"^\s*out property <brush> ([\w-]+):")
HEX_COLOR = re.compile(r"#[0-9A-Fa-f]{6}(?![0-9A-Fa-f])")

# Conditional theme tokens use dark first and light second. A single explicit
# color is constant in both schemes. Native-palette fallback colors are outside
# this static check because their value belongs to the operating system.

SERIES_PAIRS = (("chart-violet", "plot"), ("chart-magenta", "plot"))

TEXT_PAIRS = (
    ("header-text", "header"),
    ("header-secondary", "header"),
    ("foreground", "surface"),
    ("foreground", "panel"),
    ("foreground", "plot"),
    ("accent", "surface"),
    ("chart-violet", "surface"),
    ("chart-violet", "panel"),
    ("chart-violet", "plot"),
    ("accent", "panel"),
    ("accent", "plot"),
    ("warning", "plot"),
    ("observed", "plot"),
    ("error", "plot"),
    ("observed", "surface"),
    ("observed", "panel"),
    ("warning", "surface"),
    ("warning", "panel"),
    ("error", "surface"),
    ("error", "panel"),
)
GRAPHIC_PAIRS = (("chart-grid", "plot"),)


def theme_colors(source: str) -> dict[str, tuple[str, str]]:
    colors: dict[str, tuple[str, str]] = {}
    for line_number, line in enumerate(source.splitlines(), start=1):
        match = PROPERTY.match(line)
        if match is None:
            continue
        name = match.group(1)
        values = HEX_COLOR.findall(line)
        if len(values) not in (1, 2):
            raise ValueError(f"line {line_number}: ambiguous color for {name}")
        if name in colors:
            raise ValueError(f"line {line_number}: duplicate color token {name}")
        colors[name] = (values[0], values[-1])
    return colors


def relative_luminance(color: str) -> float:
    channels = [int(color[index : index + 2], 16) / 255 for index in (1, 3, 5)]
    linear = [
        channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4
        for channel in channels
    ]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def contrast_ratio(foreground: str, background: str) -> float:
    lighter, darker = sorted(
        (relative_luminance(foreground), relative_luminance(background)),
        reverse=True,
    )
    return (lighter + 0.05) / (darker + 0.05)


def composite(background, foreground, alpha):
    def channel(index):
        low = int(background[index:index + 2], 16)
        high = int(foreground[index:index + 2], 16)
        return round(low * (1 - alpha) + high * alpha)
    return "#" + "".join(f"{channel(index):02x}" for index in (1, 3, 5))


class SlintThemeContrastTests(unittest.TestCase):
    def test_gap_labels_are_readable_and_distinct_from_the_data_marks(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for index in range(2):
            label = colors["gap-label"][index]
            self.assertNotEqual(label, colors["warning"][index])
            self.assertGreaterEqual(contrast_ratio(label, colors["plot"][index]), 4.5)

    def test_pair_guides_remain_visible_through_both_shaded_intervals(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))

        for index in range(2):
            run = composite(colors["plot"][index], colors["accent"][index], 0.12)
            shaded = composite(run, colors["chart-violet"][index], 0.13)
            for ink in ("control-border", "foreground", "accent", "warning", "observed"):
                with self.subTest(index=index, ink=ink):
                    self.assertGreaterEqual(contrast_ratio(colors[ink][index], shaded), 3.0)

    def test_scale_guides_survive_tinted_quartiles_and_missing_data(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for index in range(2):
            for overlay in ((), (("accent", 0.09),), (("observed", 0.08),), (("warning", 0.08),)):
                for gap in ((), (("warning", 0.13),)):
                    layers = overlay + (("chart-violet", 0.16),) + gap

                    def painted(token):
                        result = colors[token][index]
                        for name, alpha in layers:
                            result = composite(result, colors[name][index], alpha)
                        return result

                    with self.subTest(index=index, layers=layers):
                        self.assertGreaterEqual(contrast_ratio(painted("scale-guide"), painted("plot")), 3.0)

    def test_explicit_text_pairs_meet_wcag_normal_text_threshold(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for scheme_index, scheme in enumerate(("dark", "light")):
            for foreground, background in TEXT_PAIRS:
                with self.subTest(scheme=scheme, foreground=foreground, background=background):
                    self.assertIn(foreground, colors)
                    self.assertIn(background, colors)
                    self.assertGreaterEqual(
                        contrast_ratio(
                            colors[foreground][scheme_index],
                            colors[background][scheme_index],
                        ),
                        4.5,
                        f"{scheme} {foreground} on {background} must reach 4.5:1",
                    )

    def test_chart_grid_meets_wcag_non_text_threshold(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for scheme_index, scheme in enumerate(("dark", "light")):
            for foreground, background in GRAPHIC_PAIRS + SERIES_PAIRS:
                with self.subTest(scheme=scheme, foreground=foreground, background=background):
                    self.assertIn(foreground, colors)
                    self.assertIn(background, colors)
                    self.assertGreaterEqual(
                        contrast_ratio(
                            colors[foreground][scheme_index],
                            colors[background][scheme_index],
                        ),
                        3.0,
                        f"{scheme} {foreground} on {background} must reach 3:1",
                    )

    def test_contrast_calculation_uses_wcag_relative_luminance(self):
        self.assertAlmostEqual(contrast_ratio("#000000", "#FFFFFF"), 21.0)
        self.assertAlmostEqual(contrast_ratio("#777777", "#777777"), 1.0)

    def test_theme_reader_rejects_ambiguous_explicit_colors(self):
        source = "out property <brush> surface: #FFFFFF + #000000 + #777777;"
        with self.assertRaisesRegex(ValueError, "ambiguous color for surface"):
            theme_colors(source)

    def test_chart_labels_include_all_six_series_and_selection_states(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        inks = ("accent", "warning", "observed", "error", "chart-violet", "chart-magenta", "foreground")
        for ink in inks:
            for surface in ("surface", "panel", "plot", "section-fill"):
                for scheme in (0, 1):
                    with self.subTest(ink=ink, surface=surface, scheme=scheme):
                        self.assertGreaterEqual(
                            contrast_ratio(colors[ink][scheme], colors[surface][scheme]), 4.5
                        )

    def test_inactive_periods_and_plot_controls_keep_their_edges(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for scheme in (0, 1):
            with self.subTest(scheme=scheme):
                self.assertGreaterEqual(
                    contrast_ratio(colors["inactive-ink"][scheme], colors["inactive-fill"][scheme]), 4.5
                )
                for surface in ("panel", "plot", "section-fill", "inactive-fill", "surface"):
                    with self.subTest(surface=surface):
                        self.assertGreaterEqual(
                            contrast_ratio(colors["control-border"][scheme], colors[surface][scheme]), 3.0
                        )

    def test_theme_reader_rejects_malformed_hex_colors(self):
        source = "out property <brush> surface: #FFFFFFF;"
        with self.assertRaisesRegex(ValueError, "ambiguous color for surface"):
            theme_colors(source)


if __name__ == "__main__":
    unittest.main()
