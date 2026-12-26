"""Build and smoke-test private F22.08 installation fixtures, never publish."""
from dataclasses import dataclass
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


@dataclass(frozen=True)
class PackageFile:
    source: Path
    sha256: bytes

    @classmethod
    def capture(cls, source: Path) -> "PackageFile":
        if not source.is_file() or source.is_symlink() or not source.stat().st_size:
            raise ValueError(f"Missing or invalid package input: {source.name}")
        return cls(source, digest(source))


def inventory(root: Path, binary: str) -> dict[str, PackageFile]:
    files = {
        binary: root / "experiments/slint-preview/target/release" / binary,
        "LICENSE": root / "LICENSE",
        **{f"data/{name}": root / "backend/data" / name for name in DATA},
    }
    for source in files.values():
        if not source.resolve().is_relative_to(root.resolve()):
            raise ValueError(f"Missing or invalid package input: {source.name}")
    return {name: PackageFile.capture(source) for name, source in files.items()}


def digest(path: Path) -> bytes:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def verify(directory: Path, files: dict[str, PackageFile]) -> None:
    actual = {p.relative_to(directory).as_posix() for p in directory.rglob("*")
              if p.is_file() or p.is_symlink()}
    if actual != set(files):
        raise ValueError("Unexpected package contents")
    for name, item in files.items():
        target = directory / name
        if target.is_symlink() or item.sha256 != digest(target):
            raise ValueError(f"Package mismatch: {name}")


def portable(work: Path, files: dict[str, PackageFile]) -> Path:
    archive = work / f"{NAME}.zip"
    with zipfile.ZipFile(archive, "x") as package:
        for name, item in files.items():
            package.write(item.source, name)
    destination = work / "Portable installation"
    with zipfile.ZipFile(archive) as package:
        if sorted(package.namelist()) != sorted(files):
            raise ValueError("Invalid portable manifest")
        for name in files:
            package.extract(name, destination)
    return destination


CURRENT_VERSION = "0.1.0~ci1"
PREVIOUS_VERSION = "0.0.9~ci1"
PREFIX = Path("opt") / NAME


def build_deb(work: Path, files: dict[str, PackageFile], version: str) -> Path:
    if version not in (PREVIOUS_VERSION, CURRENT_VERSION):
        raise ValueError("Unexpected package version")
    if set(files) != {NAME, "LICENSE", *(f"data/{name}" for name in DATA)}:
        raise ValueError("Invalid Debian manifest")
    stage = work / f"stage-{version}"
    stage.mkdir()
    for name, item in files.items():
        target = stage / PREFIX / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(item.source, target)
        target.chmod(0o755 if name == NAME else 0o644)
    verify(stage / PREFIX, files)
    control = stage / "DEBIAN/control"
    control.parent.mkdir()
    control.write_text(
        f"Package: {NAME}\nVersion: {version}\nArchitecture: amd64\n"
        "Maintainer: OBDium <noreply@example.invalid>\n"
        "Description: OBDium Slint private installation fixture\n",
        encoding="utf-8",
    )
    package = work / f"{NAME}-{version}.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, package],
                   check=True, timeout=120)
    return package


def smoke(work: Path, installed: Path, files: dict[str, PackageFile]) -> None:
    verify(installed, files)
    env = os.environ.copy()
    env.pop("OBDIUM_RESOURCE_DATA_DIR", None)
    windows = sys.platform == "win32"
    command = [str(installed / (NAME + ".exe" if windows else NAME)), "--smoke-test"]
    if not windows:
        home = work / "test home"
        home.mkdir(exist_ok=True)
        env.update(HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                   XDG_DATA_HOME=str(home / ".local/share"), XDG_CACHE_HOME=str(home / ".cache"),
                   XDG_STATE_HOME=str(home / ".local/state"))
        command = ["xvfb-run", "-a", "timeout", "--kill-after=5s", "30s",
                   "env", "-u", "WAYLAND_DISPLAY", "-u", "WAYLAND_SOCKET", *command]
    subprocess.run(command, cwd=work, env=env, check=True, timeout=45)
    verify(installed, files)


def verify_registration(records: str, version: str | None) -> None:
    expected = "" if version is None else f"{NAME}\tinstall ok installed\t{version}\n"
    if records != expected:
        raise ValueError("Unexpected private dpkg registration")


def verify_rejection(status: int, error: str) -> None:
    if status != 1 or "invalid.deb' is not a Debian format archive" not in error:
        raise ValueError(f"Unexpected invalid package rejection ({status}): {error[:512]}")


def create_private_root(work: Path) -> Path:
    root = work.resolve(strict=True) / "private root"
    root.mkdir(mode=0o700)
    admin = root / "var/lib/dpkg"
    admin.mkdir(parents=True)
    (admin / "status").touch(exist_ok=False)
    return root


class PrivateDpkg:
    """Only for the locally built, script-free fixtures in a fresh temporary directory."""

    def __init__(self, work: Path):
        if sys.platform != "linux" or os.geteuid() == 0:
            raise RuntimeError("The private dpkg fixture requires an unprivileged Linux user")
        self.work = work.resolve(strict=True)
        self.root = create_private_root(self.work)
        self.admin = self.root / "var/lib/dpkg"
        self.installed = self.root / PREFIX
        self.env = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LC_ALL": "C",
                    "HOME": str(self.work), "TMPDIR": str(self.work)}

    def _check_paths(self) -> None:
        for directory in (self.root, self.admin):
            if directory.resolve(strict=True) != directory:
                raise ValueError("Unexpected dpkg root")

    def _invoke(self, *args: str | Path, reject: bool = False) -> None:
        # --force-not-root permits a non-root process, never sudo or the host database.
        self._check_paths()
        result = subprocess.run(
            ["dpkg", f"--root={self.root}", f"--admindir={self.admin}",
             f"--log={self.work / 'private.log'}", "--force-not-root", *args],
            cwd=self.work, env=self.env, check=not reject, text=True, timeout=60,
            stderr=subprocess.PIPE if reject else None,
        )
        if reject:
            verify_rejection(result.returncode, result.stderr)

    def verify_version(self, version: str | None) -> None:
        self._check_paths()
        result = subprocess.run(
            ["dpkg-query", f"--admindir={self.admin}", "--show",
             r"--showformat=${Package}\t${Status}\t${Version}\n"],
            cwd=self.work, env=self.env, check=True, stdout=subprocess.PIPE,
            text=True, timeout=15,
        )
        verify_registration(result.stdout, version)

    def install(self, package: Path, version: str) -> None:
        self._invoke("--install", package)
        self.verify_version(version)

    def reject_invalid_upgrade(self) -> None:
        invalid = self.work / "invalid.deb"
        invalid.write_bytes(b"OBDium invalid upgrade fixture\n")
        self._invoke("--install", invalid, reject=True)
        self.verify_version(PREVIOUS_VERSION)

    def remove(self) -> None:
        self._invoke("--purge", NAME)
        self.verify_version(None)


def check_debian(work: Path, files: dict[str, PackageFile]) -> None:
    current = build_deb(work, files, CURRENT_VERSION)
    destination = work / "Clean installation"
    subprocess.run(["dpkg-deb", "--extract", current, destination],
                   check=True, timeout=60)
    smoke(work, destination / PREFIX, files)

    # The binary is identical. A distinct file detects a version-only upgrade.
    old_license = work / "previous-license"
    old_license.write_bytes(files["LICENSE"].source.read_bytes() + b"\n")
    previous_files = {**files, "LICENSE": PackageFile.capture(old_license)}
    previous = build_deb(work, previous_files, PREVIOUS_VERSION)
    manager = PrivateDpkg(work)
    manager.verify_version(None)
    manager.install(previous, PREVIOUS_VERSION)
    smoke(work, manager.installed, previous_files)

    # dpkg should leave the non-empty directory behind and report it on removal.
    marker = manager.installed / "preserve.txt"
    marker.write_bytes(b"unmanaged")
    extra = {marker.name: PackageFile.capture(marker)}
    user = work / "test home/.config/obdium/ui-language.json"
    user.parent.mkdir(parents=True, exist_ok=True)
    user.write_bytes(
        b'{"format":"obdium-ui-language","version":1,"language":"portuguese_portugal"}\n'
    )
    user_snapshot = PackageFile.capture(user)

    def preserved() -> None:
        if user.is_symlink() or not user.is_file() or digest(user) != user_snapshot.sha256:
            raise ValueError("User data changed during private package test")

    manager.reject_invalid_upgrade()
    smoke(work, manager.installed, {**previous_files, **extra})
    preserved()
    manager.install(current, CURRENT_VERSION)
    smoke(work, manager.installed, {**files, **extra})
    preserved()

    # Explicit recovery via removal and reinstall. No claim of automatic rollback.
    manager.remove()
    verify(manager.installed, extra)
    preserved()
    manager.install(previous, PREVIOUS_VERSION)
    smoke(work, manager.installed, {**previous_files, **extra})
    preserved()
    manager.remove()
    verify(manager.installed, extra)
    preserved()
    print("Private DEB install, invalid update, upgrade, recovery and removal verified")


def main() -> None:
    if sys.platform not in ("win32", "linux"):
        raise SystemExit("Only Windows and Linux are active")
    windows = sys.platform == "win32"
    binary = NAME + (".exe" if windows else "")
    files = inventory(ROOT, binary)
    with tempfile.TemporaryDirectory(prefix="obdium-native-") as directory:
        work = Path(directory).resolve(strict=True)
        if windows:
            smoke(work, portable(work, files), files)
        else:
            check_debian(work, files)


if __name__ == "__main__":
    main()
