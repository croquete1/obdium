"""Build and smoke-test private F22.08 installation fixtures, never publish."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
NAME = "obdium-slint-preview"
DATA = ("code-descriptions.sqlite", "model-pids.sqlite", "requests.json", "vpic.sqlite.xz")


def inventory(root: Path, binary: str) -> dict[str, Path]:
    files = {
        binary: root / "experiments/slint-preview/target/release" / binary,
        "LICENSE": root / "LICENSE",
        **{f"data/{name}": root / "backend/data" / name for name in DATA},
    }
    for source in files.values():
        if (not source.is_file() or source.is_symlink()
                or not source.resolve().is_relative_to(root.resolve())
                or not source.stat().st_size):
            raise ValueError(f"Missing or invalid package input: {source.name}")
    return files


def digest(path: Path) -> bytes:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def verify(directory: Path, files: dict[str, Path]) -> None:
    actual = {p.relative_to(directory).as_posix() for p in directory.rglob("*")
              if p.is_file() or p.is_symlink()}
    if actual != set(files):
        raise ValueError("Unexpected package contents")
    for name, source in files.items():
        target = directory / name
        if target.is_symlink() or digest(source) != digest(target):
            raise ValueError(f"Package mismatch: {name}")


def portable(work: Path, files: dict[str, Path]) -> Path:
    archive = work / f"{NAME}.zip"
    with zipfile.ZipFile(archive, "x") as package:
        for name, source in files.items():
            package.write(source, name)
    destination = work / "Portable installation"
    with zipfile.ZipFile(archive) as package:
        if sorted(package.namelist()) != sorted(files):
            raise ValueError("Invalid portable manifest")
        for name in files:
            package.extract(name, destination)
    return destination


def debian(work: Path, files: dict[str, Path]) -> Path:
    stage = work / "stage"
    prefix = Path("opt") / NAME
    for name, source in files.items():
        target = stage / prefix / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        target.chmod(0o755 if name == NAME else 0o644)
    control = stage / "DEBIAN/control"
    control.parent.mkdir()
    control.write_text(
        f"Package: {NAME}\nVersion: 0.1.0~ci1\nArchitecture: amd64\n"
        "Maintainer: OBDium <noreply@example.invalid>\n"
        "Description: OBDium Slint private installation fixture\n",
        encoding="utf-8",
    )
    package = work / f"{NAME}.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, package],
                   check=True, timeout=120)
    destination = work / "Clean installation"
    subprocess.run(["dpkg-deb", "--extract", package, destination],
                   check=True, timeout=60)
    return destination / prefix


def main() -> None:
    if sys.platform not in ("win32", "linux"):
        raise SystemExit("Only Windows and Linux are active")
    windows = sys.platform == "win32"
    binary = NAME + (".exe" if windows else "")
    files = inventory(ROOT, binary)
    with tempfile.TemporaryDirectory(prefix="obdium-native-") as directory:
        work = Path(directory)
        installed = portable(work, files) if windows else debian(work, files)
        verify(installed, files)
        env = os.environ.copy()
        env.pop("OBDIUM_RESOURCE_DATA_DIR", None)
        command = [str(installed / binary), "--smoke-test"]
        if not windows:
            command = ["xvfb-run", "-a", "timeout", "--kill-after=5s", "30s",
                       "env", "-u", "WAYLAND_DISPLAY", "-u", "WAYLAND_SOCKET", *command]
        subprocess.run(command, cwd=work, env=env, check=True, timeout=45)
        verify(installed, files)


if __name__ == "__main__":
    main()
