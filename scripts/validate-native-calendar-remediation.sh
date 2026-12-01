#!/usr/bin/env bash
# Validation-only candidate. Never modify production refs or hand-edit locks.
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: $0 <disposable checkout> <evidence directory>" >&2
    exit 2
fi
root="$1"
evidence="$2"
mkdir -p "$evidence"
evidence="$(cd "$evidence" && pwd)"
cd "$root"
test -z "$(git status --porcelain)"
git rev-parse HEAD > "$evidence/candidate-base.txt"

python3 - <<'PY'
from pathlib import Path

def replace_once(path, old, new):
    p = Path(path)
    text = p.read_text(encoding="utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"Unexpected source context: {path}")
    p.write_text(text.replace(old, new), encoding="utf-8")

for path in ("backend/Cargo.toml", "experiments/core-probe/Cargo.toml"):
    replace_once(path, 'chrono = "0.4.45"\n', 'time = "=0.3.55"\n')

path = "backend/src/vin/attributes.rs"
replace_once(path, "use chrono::Datelike;\n", "")
replace_once(path, "impl VIN {", """// Keep the existing model-year window rule, with an explicit UTC year.
fn apply_model_year_window(model_year: i32, utc_year: i32) -> i32 {
    if model_year > utc_year + 1 {
        model_year - 30
    } else {
        model_year
    }
}

impl VIN {""")
replace_once(path, """        if model_year > chrono::Utc::now().year() + 1 {
            model_year -= 30;
        }

        Ok(model_year)""", """        Ok(apply_model_year_window(
            model_year,
            time::OffsetDateTime::now_utc().year(),
        ))""")
p = Path(path)
p.write_text(p.read_text(encoding="utf-8") + """

#[cfg(test)]
mod calendar_remediation_tests {
    use super::*;
    use time::{Date, Month};

    #[test]
    fn model_year_window_preserves_utc_new_year_boundary() {
        let before = Date::from_calendar_date(2026, Month::December, 31)
            .unwrap()
            .with_hms(23, 59, 59)
            .unwrap()
            .assume_utc();
        let after = Date::from_calendar_date(2027, Month::January, 1)
            .unwrap()
            .midnight()
            .assume_utc();

        assert_eq!(apply_model_year_window(2027, before.year()), 2027);
        assert_eq!(apply_model_year_window(2028, before.year()), 1998);
        assert_eq!(apply_model_year_window(2028, after.year()), 2028);
        assert_eq!(apply_model_year_window(1998, after.year()), 1998);
    }
}
""", encoding="utf-8")

# Fail closed if there are additional direct Chrono call sites.
for path in Path("backend/src").rglob("*.rs"):
    text = path.read_text(encoding="utf-8")
    if "chrono::" in text or "use chrono" in text:
        raise SystemExit(f"Remaining direct Chrono use: {path}")
PY

# Let Cargo resolve only changes needed by workspace manifests.
for manifest in backend/Cargo.toml experiments/core-probe/Cargo.toml experiments/slint-preview/Cargo.toml; do
    cargo +1.100.0 update --workspace --manifest-path "$manifest"
    cargo +1.100.0 metadata --locked --format-version 1 --no-deps --manifest-path "$manifest" > /dev/null
done

cargo +1.100.0 fmt --manifest-path experiments/core-probe/Cargo.toml --all
cargo +1.100.0 fmt --manifest-path experiments/core-probe/Cargo.toml --all -- --check

python3 - <<'PY'
import subprocess
import tomllib
from pathlib import Path

expected = {
    "backend/Cargo.toml", "backend/Cargo.lock",
    "backend/src/vin/attributes.rs",
    "experiments/core-probe/Cargo.toml", "experiments/core-probe/Cargo.lock",
    "experiments/slint-preview/Cargo.lock",
}
changed = set(subprocess.check_output(["git", "diff", "--name-only"], text=True).splitlines())
if not changed <= expected or not {"backend/Cargo.toml", "backend/src/vin/attributes.rs",
                                  "experiments/core-probe/Cargo.toml",
                                  "experiments/core-probe/Cargo.lock"} <= changed:
    raise SystemExit(f"Unexpected change scope: {sorted(changed)}")
for path in ("experiments/core-probe/Cargo.lock", "experiments/slint-preview/Cargo.lock",
             "backend/Cargo.lock"):
    packages = tomllib.loads(Path(path).read_text(encoding="utf-8"))["package"]
    chrono = [p["version"] for p in packages if p["name"] == "chrono"]
    print(f"{path}: {len(packages)} records; Chrono versions: {chrono}")
    if path == "experiments/core-probe/Cargo.lock" and chrono:
        raise SystemExit("Headless candidate still resolves Chrono")
PY

git diff --binary > "$evidence/calendar-remediation.patch"
git diff --stat > "$evidence/calendar-remediation.stat"
cp experiments/core-probe/Cargo.lock "$evidence/core-Cargo.lock"
cp experiments/slint-preview/Cargo.lock "$evidence/native-Cargo.lock"
cargo +1.100.0 tree --locked --manifest-path experiments/core-probe/Cargo.toml --edges normal,build > "$evidence/core-tree.txt"
cargo +1.100.0 tree --locked --manifest-path experiments/slint-preview/Cargo.toml --edges normal,build > "$evidence/native-tree.txt"
cargo +1.100.0 test --locked --manifest-path experiments/core-probe/Cargo.toml --all-targets
cargo +1.100.0 clippy --locked --manifest-path experiments/core-probe/Cargo.toml --all-targets -- -D warnings
cargo +1.100.0 build --locked --release --manifest-path experiments/core-probe/Cargo.toml
# No build or test may silently change the generated candidate patch.
git diff --binary | cmp - "$evidence/calendar-remediation.patch"
