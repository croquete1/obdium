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

TEXT_PAIRS = (
    ("inactive-ink", "inactive-fill"),
    ("foreground", "section-fill"),
    ("plot", "accent"),
    ("plot", "foreground"),
    ("header-text", "header"),
    ("header-secondary", "header"),
    ("foreground", "surface"),
    ("foreground", "panel"),
    ("foreground", "plot"),
    ("accent", "surface"),
    ("accent", "panel"),
    ("accent", "plot"),
    ("observed", "surface"),
    ("observed", "panel"),
    ("warning", "surface"),
    ("warning", "panel"),
    ("warning", "plot"),
    ("error", "surface"),
    ("error", "panel"),
    ("error", "plot"),
)
GRAPHIC_PAIRS = (
    ("chart-grid", "plot"),
    ("plot", "error"),
    ("plot", "warning"),
    ("accent", "section-fill"),
    ("error", "section-fill"),
    ("warning", "section-fill"),
    ("control-border", "section-fill"),
    ("control-border", "inactive-fill"),
    ("control-border", "panel"),
    ("control-border", "surface"),
    ("control-border", "plot"),
    ("border", "surface"),
    ("border", "panel"),
    ("observed", "plot"),
    ("inactive-ink", "plot"),
)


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


class SlintThemeContrastTests(unittest.TestCase):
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
            for foreground, background in GRAPHIC_PAIRS:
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

    def test_enabled_choices_keep_contrast_on_both_sides_of_their_border(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for index, scheme in enumerate(("dark", "light")):
            for edge in ("control-border", "accent"):
                for fill in ("plot", "panel", "surface"):
                    with self.subTest(scheme=scheme, edge=edge, fill=fill):
                        self.assertIn(edge, colors)
                        self.assertGreaterEqual(
                            contrast_ratio(colors[edge][index], colors[fill][index]),
                            3.0,
                        )

    def test_enabled_input_focus_and_resting_edges(self):
        theme = THEME_PATH.read_text(encoding="utf-8")
        editor = theme.split("export component WorkbenchLineEdit", 1)[1].split("\n}", 1)[0]
        self.assertIn("editor.has-focus ? WorkbenchTheme.accent : WorkbenchTheme.control-border", editor)
        colors = theme_colors(theme)
        for scheme in (0, 1):
            for fill in ("plot", "inactive-fill"):
                self.assertGreaterEqual(contrast_ratio(colors["inactive-ink"][scheme], colors[fill][scheme]), 4.5)
            for edge in ("accent", "control-border"):
                for fill in ("plot", "surface", "panel"):
                    self.assertGreaterEqual(contrast_ratio(colors[edge][scheme], colors[fill][scheme]), 3)

    def test_button_focus_has_two_edges_and_pressed_feedback_on_all_fills(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        button = THEME_PATH.with_name("workbench-button.slint").read_text(encoding="utf-8")
        focus = button.split("if root.has-focus : Rectangle {", 1)[1].split("}", 1)[0]
        self.assertIn("border-width: 2px;", focus)
        self.assertIn("border-color: WorkbenchTheme.plot;", focus)
        self.assertIn("hit.pressed || (root.primary && hit.has-hover)", button)
        self.assertIn("background: root.ink;", button)
        for index in range(2):
            for outer, inner in (("foreground", "plot"), ("section-fill", "foreground"),
                                 ("accent", "plot")):
                self.assertGreaterEqual(contrast_ratio(colors[outer][index], colors[inner][index]), 4.5)

    def test_chart_frame_and_committed_choice_have_contrast_on_both_sides(self):
        source = THEME_PATH.read_text(encoding="utf-8")
        colors = theme_colors(source)
        chart = source.split("export component WorkbenchChart", 1)[1].split("top-label :=", 1)[0]
        self.assertIn("border-color: WorkbenchTheme.control-border;", chart)
        self.assertIn("clip: true;", chart)
        self.assertNotIn("border-radius:", chart)
        for index in range(2):
            for fill in ("plot", "panel", "surface"):
                self.assertGreaterEqual(contrast_ratio(colors["control-border"][index], colors[fill][index]), 3)
            for fill in ("plot", "panel", "section-fill"):
                self.assertGreaterEqual(contrast_ratio(colors["accent"][index], colors[fill][index]), 3)
            self.assertGreaterEqual(contrast_ratio(colors["plot"][index], colors["accent"][index]), 4.5)

    def test_choice_preview_and_keyboard_focus_remain_legible_on_both_fills(self):
        colors = theme_colors(THEME_PATH.read_text(encoding="utf-8"))
        for index, scheme in enumerate(("dark", "light")):
            for surface in ("panel", "plot", "section-fill"):
                with self.subTest(scheme=scheme, surface=surface):
                    background = colors[surface][index]
                    self.assertGreaterEqual(contrast_ratio(colors["foreground"][index], background), 4.5)
                    self.assertGreaterEqual(contrast_ratio(colors["accent"][index], background), 3.0)

    def test_contrast_calculation_uses_wcag_relative_luminance(self):
        self.assertAlmostEqual(contrast_ratio("#000000", "#FFFFFF"), 21.0)
        self.assertAlmostEqual(contrast_ratio("#777777", "#777777"), 1.0)

    def test_theme_reader_rejects_ambiguous_explicit_colors(self):
        source = "out property <brush> surface: #FFFFFF + #000000 + #777777;"
        with self.assertRaisesRegex(ValueError, "ambiguous color for surface"):
            theme_colors(source)

    def test_theme_reader_rejects_malformed_hex_colors(self):
        source = "out property <brush> surface: #FFFFFFF;"
        with self.assertRaisesRegex(ValueError, "ambiguous color for surface"):
            theme_colors(source)


if __name__ == "__main__":
    unittest.main()
