"""Check the machine-verifiable OBDium governance contract.

This is not a semantic review, security scanner or proof of engineering quality.
"""
import re
import sys
from pathlib import Path

CRITERIA = (
    "Clean Code", "Architecture", "Security", "Performance", "Tests",
    "CodeRabbit", "CI/CD", "Merges", "Roadmap",
)


def without_fenced_examples(policy: str) -> tuple[str, bool]:
    """Ignore top-level Markdown fenced code, not actual engineering rules."""
    lines = []
    fence = None
    for line in policy.splitlines(keepends=True):
        match = re.match(r"^ {0,3}(`{3,}|~{3,})([^\r\n]*)", line)
        if fence is not None:
            if (match and match[1][0] == fence[0] and len(match[1]) >= len(fence)
                    and not match[2].strip()):
                fence = None
            lines.append("\n")
        elif match and (match[1][0] == "~" or "`" not in match[2]):
            fence = match[1]
            lines.append("\n")
        else:
            lines.append(line)
    return "".join(lines), fence is not None


def check(root: Path) -> list[str]:
    errors = []
    documents = {}
    for name in ("AGENTS.md", "CLAUDE.md", "docs/ROADMAP.md"):
        try:
            documents[name] = (root / name).read_text(encoding="utf-8")
        except (OSError, UnicodeError) as exc:
            errors.append(f"{name}: cannot read required file: {exc}")

    if "CLAUDE.md" in documents and documents["CLAUDE.md"] != "@AGENTS.md\n":
        errors.append("CLAUDE.md must contain only @AGENTS.md and a final newline.")

    if "AGENTS.md" in documents:
        policy, unclosed = without_fenced_examples(documents["AGENTS.md"])
        if unclosed:
            errors.append("AGENTS.md contains an unclosed fenced code block.")
        if not policy.startswith("# OBDium"):
            errors.append("AGENTS.md must identify the OBDium policy.")
        if "(docs/ROADMAP.md)" not in policy:
            errors.append("AGENTS.md must link to the canonical roadmap.")
        sections = re.split(r"(?m)^## ", policy)
        matches = []
        for section in sections[1:]:
            heading = section.partition("\n")[0]
            if not heading.strip():
                errors.append("AGENTS.md must not contain empty section headings.")
            if heading == "Mandatory engineering criteria":
                matches.append(section)
        if len(matches) != 1:
            errors.append("AGENTS.md must have exactly one mandatory criteria section.")
        else:
            labels = re.findall(r"(?m)^- \*\*([^*]+):\*\* ", matches[0])
            for name in CRITERIA:
                if labels.count(name) != 1:
                    errors.append(f"Mandatory criterion {name!r} must occur exactly once.")
        numbers = [
            int(number) for number in re.findall(r"(?m)^(\d+)\. \S", policy)
        ]
        if not numbers or numbers != list(range(1, len(numbers) + 1)):
            errors.append("Numbered engineering rules must be contiguous, starting at 1.")

    if "docs/ROADMAP.md" in documents and not documents["docs/ROADMAP.md"].strip():
        errors.append("The canonical roadmap must not be empty.")
    return errors


def main() -> int:
    root = Path(__file__).resolve().parents[1]
    errors = check(root)
    if errors:
        for error in errors:
            print(f"House Rules: {error}", file=sys.stderr)
        return 1
    print("House Rules: structural governance checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
