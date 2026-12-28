"""Build and smoke-test private F22.08 installation fixtures, never publish."""
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import struct
import stat
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
NAME = "obdium-slint-preview"
APP_IDENTIFIER = "com.obdium.app"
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


def verify_windows_gui_subsystem(binary: Path) -> None:
    """Require packaged Windows executables to use the GUI PE subsystem."""
    try:
        size = binary.stat().st_size
        if size < 64:
            raise ValueError("Invalid Windows executable header")
        with binary.open("rb") as stream:
            if stream.read(2) != b"MZ":
                raise ValueError("Invalid Windows executable header")
            stream.seek(0x3C)
            offset_bytes = stream.read(4)
            if len(offset_bytes) != 4:
                raise ValueError("Invalid Windows executable header")
            pe_offset = struct.unpack("<I", offset_bytes)[0]
            if pe_offset < 64 or pe_offset > size - 24:
                raise ValueError("Invalid Windows executable header")
            stream.seek(pe_offset)
            if stream.read(4) != bytes((80, 69, 0, 0)):
                raise ValueError("Invalid Windows executable header")
            coff = stream.read(20)
            if len(coff) != 20:
                raise ValueError("Invalid Windows executable header")
            optional_size = struct.unpack_from("<H", coff, 16)[0]
            optional_offset = pe_offset + 24
            if optional_size < 70 or optional_offset + optional_size > size:
                raise ValueError("Invalid Windows executable header")
            stream.seek(optional_offset)
            optional = stream.read(70)
            if len(optional) != 70 or struct.unpack_from("<H", optional)[0] not in (0x10B, 0x20B):
                raise ValueError("Invalid Windows executable header")
            subsystem = struct.unpack_from("<H", optional, 68)[0]
            if subsystem != 2:
                raise ValueError("Windows executable must use the GUI subsystem")
    except OSError as error:
        raise ValueError("Cannot inspect Windows executable header") from error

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


def previous_inventory(work: Path, current: dict[str, PackageFile], binary: str,
                       baseline: Path | None) -> dict[str, PackageFile]:
    previous = current
    if baseline is not None:
        if baseline.is_symlink() or baseline.resolve() != baseline.parent.resolve() / baseline.name:
            raise ValueError("Invalid baseline directory")
        previous = inventory(baseline, binary)
        if previous[binary].sha256 == current[binary].sha256:
            raise ValueError("Cannot verify an upgrade with the same executable")
        print(f"Previous executable SHA-256 {previous[binary].sha256.hex()}")
        print(f"Current executable SHA-256 {current[binary].sha256.hex()}")

    # Retain the independent non-executable marker in both test modes.
    licence = work / "previous-license"
    with licence.open("xb") as stream:
        stream.write(previous["LICENSE"].source.read_bytes() + b"\n")
    marker = PackageFile.capture(licence)
    if marker.sha256 == current["LICENSE"].sha256:
        raise ValueError("Missing version marker in the previous package")
    return {**previous, "LICENSE": marker}


def digest(path: Path) -> bytes:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def _package_manifest(files: dict[str, PackageFile]) -> str:
    binary = next((name for name in (NAME, NAME + ".exe") if name in files), None)
    if binary is None or set(files) != {
        binary, "LICENSE", *(f"data/{name}" for name in DATA)
    }:
        raise ValueError("Invalid package manifest")
    return binary


def _regular_entry(path: Path, mode_check) -> bool:
    try:
        details = path.lstat()
    except OSError:
        return False
    # Windows junctions and other reparse points are not ordinary directories.
    return (mode_check(details.st_mode)
            and not (getattr(details, "st_file_attributes", 0)
                     & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400)))


def verify(directory: Path, files: dict[str, PackageFile],
           unmanaged: dict[str, PackageFile] | None = None) -> None:
    _package_manifest(files)
    unmanaged = unmanaged or {}
    # The package never owns these: only new plain names beside the payload.
    for name in unmanaged:
        if name in {"", ".", "..", "data", *files} or "/" in name or "\\" in name:
            raise ValueError("Invalid unmanaged file")
    _verify_tree(directory, {**files, **unmanaged})


def _verify_tree(directory: Path, files: dict[str, PackageFile]) -> None:
    # Check only the reviewed directory tree. Do not descend into an unexpected
    # directory, junction, symlink or special file, even if it is empty.
    expected: dict[Path, set[str]] = {directory: set()}
    for name in files:
        path = directory / name
        while path != directory:
            expected.setdefault(path.parent, set()).add(path.name)
            path = path.parent
    for parent, children in expected.items():
        if (not _regular_entry(parent, stat.S_ISDIR)
                or {entry.name for entry in parent.iterdir()} != children):
            raise ValueError("Unexpected package contents")
    for name, item in files.items():
        target = directory / name
        if not _regular_entry(target, stat.S_ISREG) or item.sha256 != digest(target):
            raise ValueError(f"Package mismatch: {name}")


def portable(work: Path, files: dict[str, PackageFile]) -> Path:
    _package_manifest(files)
    archive = work / f"{NAME}.zip"
    destination = work / "Portable installation"
    try:
        destination.lstat()
    except FileNotFoundError:
        pass
    else:
        raise FileExistsError("Portable installation already exists")
    for name, item in files.items():
        if not _regular_entry(item.source, stat.S_ISREG) or digest(item.source) != item.sha256:
            raise ValueError(f"Package mismatch: {name}")
    with zipfile.ZipFile(archive, "x") as package:
        for name, item in files.items():
            package.write(item.source, name)
    # Exclusive creation also rejects a destination that appeared during packing.
    destination.mkdir()
    with zipfile.ZipFile(archive) as package:
        if sorted(package.namelist()) != sorted(files):
            raise ValueError("Invalid portable manifest")
        for name in files:
            package.extract(name, destination)
    verify(destination, files)
    return destination


CURRENT_VERSION = "0.1.0~ci1"
PREVIOUS_VERSION = "0.0.9~ci1"
PREFIX = Path("opt") / NAME


def stage_payload(destination: Path, files: dict[str, PackageFile], binary: str) -> None:
    if _package_manifest(files) != binary:
        raise ValueError("Invalid package manifest")
    destination.mkdir(parents=True)
    for name, item in files.items():
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(item.source, target)
        if binary == NAME:
            target.chmod(0o755 if name == NAME else 0o644)
    verify(destination, files)


def build_deb(work: Path, files: dict[str, PackageFile], version: str) -> Path:
    if version not in (PREVIOUS_VERSION, CURRENT_VERSION):
        raise ValueError("Unexpected package version")
    stage = work / f"stage-{version}"
    stage.mkdir()
    stage_payload(stage / PREFIX, files, NAME)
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


def _legacy_preferences(auto_connect: bool) -> dict[str, object]:
    return {
        "format": "obdium-legacy-preferences",
        "version": 1,
        "settings": {
            "saveDtcs": True, "autoCheckCodes": False, "autoConnect": auto_connect,
            "hideNotifications": False, "showPartialVin": False, "deleteLogsOnExit": False,
            "connectionConfig": {"protocol": 5, "baudRate": "115200",
                                 "serialPort": "hidden-fixture-port"},
            "unitPreferences": {
                "speed": "MilesPerHour", "distance": "Miles", "temperature": "Fahrenheit",
                "torque": "FootPounds", "pressure": "PSI", "flowRate": "GallonsPerHour",
            },
        },
    }


def _profile_data(home: Path) -> Path:
    return home / (".config" if sys.platform == "win32" else ".local/share")


@dataclass(frozen=True)
class UpgradeProfile:
    """One disposable user per installer run. Never re-seed on a retry or recovery."""
    home: Path
    files: tuple[PackageFile, ...]

    @classmethod
    def create(cls, work: Path) -> "UpgradeProfile":
        home = work.resolve(strict=True) / "test home"
        home.mkdir(mode=0o700)
        config = home / ".config/obdium"
        data = _profile_data(home)
        payload = {
            config / "ui-language.json": {"format": "obdium-ui-language", "version": 1,
                                          "language": "portuguese_portugal"},
            config / "preferences.json": _legacy_preferences(True),
            config / "preferences.json.bak": _legacy_preferences(False),
            config / "display-units.json": {"format": "obdium-display-units", "version": 1,
                                            "units": {"speed": "metric", "temperature": "metric"}},
            data / APP_IDENTIFIER / "requests.json": [
                {"request": "010D", "request_type": "PIDCommand", "response": "41 0D 2A"},
                {"request": "010C", "request_type": "PIDCommand", "response": ""},
            ],
        }
        for path, content in payload.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("x", encoding="utf-8", newline="\n") as stream:
                json.dump(content, stream, separators=(",", ":"))
                stream.write("\n")
        return cls(home, tuple(PackageFile.capture(path) for path in payload))

    def launch_directory(self, work: Path) -> Path:
        # Windows Installer may supply the 8.3 spelling of the same temp path.
        directory = work.resolve(strict=True)
        if directory / "test home" != self.home:
            raise ValueError("The launch directory does not own this profile")
        return directory

    def environment(self) -> dict[str, str]:
        env = os.environ.copy()
        env.pop("OBDIUM_RESOURCE_DATA_DIR", None)
        config = self.home / ".config"
        data = _profile_data(self.home)
        env.update(HOME=str(self.home), APPDATA=str(config), XDG_CONFIG_HOME=str(config),
                   XDG_DATA_HOME=str(data), XDG_CACHE_HOME=str(self.home / ".cache"),
                   XDG_STATE_HOME=str(self.home / ".local/state"))
        return env

    def verify(self) -> None:
        for item in self.files:
            path = item.source
            if (not path.is_file() or path.is_symlink() or path.resolve(strict=True) != path
                    or digest(path) != item.sha256):
                raise ValueError(f"Upgrade changed user data: {path.name}")

        # A read-only smoke must not silently start a second persistent
        # profile. Compare the immediate children of each expected directory
        # rather than recursing into unexpected paths (including links).
        roots = {self.home / ".config", _profile_data(self.home)}
        expected: dict[Path, set[str]] = {}
        for item in self.files:
            path = item.source
            root = next((entry for entry in roots if path.is_relative_to(entry)), None)
            if root is None:
                raise ValueError("Unexpected persistent profile root")
            while path != root:
                expected.setdefault(path.parent, set()).add(path.name)
                path = path.parent
        for directory, children in expected.items():
            if (not directory.is_dir() or directory.is_symlink()
                    or directory.resolve(strict=True) != directory
                    or {entry.name for entry in directory.iterdir()} != children):
                raise ValueError("Unexpected persistent profile contents")


PROFILE_VERIFIED = b"Synthetic upgrade profile verified"
PROFILE_REJECTED = b"Synthetic upgrade profile verification failed"
WINDOW_VERIFIED = b"Native window smoke passed"
RUST_PROFILE_REJECTED = b'Error: Custom { kind: Other, error: "' + PROFILE_REJECTED + b'" }'


def verify_profile_rejection(status: int, stdout: bytes, stderr: bytes) -> None:
    # Rust's Result-returning main prints the wrapped io::Error. On Linux
    # xvfb-run may merge stderr into stdout. Do not join partial lines.
    lines = stdout.splitlines() + stderr.splitlines()
    markers = sum(line in (PROFILE_REJECTED, RUST_PROFILE_REJECTED) for line in lines)
    if (status != 1 or markers != 1
            or stdout.count(PROFILE_REJECTED) + stderr.count(PROFILE_REJECTED) != 1
            or any(marker in stream for marker in (PROFILE_VERIFIED, WINDOW_VERIFIED)
                   for stream in (stdout, stderr))):
        raise ValueError(f"Unexpected negative profile result (status {status}, markers {markers})")


def verify_profile_result(stdout: bytes, stderr: bytes = b"") -> None:
    lines = stdout.splitlines()
    window_positions = [
        index for index, line in enumerate(lines)
        if line == WINDOW_VERIFIED or (line.startswith(WINDOW_VERIFIED + b": ")
                                       and len(line) > len(WINDOW_VERIFIED) + 2)
    ]
    if (lines.count(PROFILE_VERIFIED) != 1 or len(window_positions) != 1
            or lines.index(PROFILE_VERIFIED) >= window_positions[0]
            or stdout.count(PROFILE_VERIFIED) + stderr.count(PROFILE_VERIFIED) != 1
            or stdout.count(WINDOW_VERIFIED) + stderr.count(WINDOW_VERIFIED) != 1
            or PROFILE_REJECTED in stdout or PROFILE_REJECTED in stderr):
        raise ValueError("Missing or ambiguous installed profile or native window verification")


def smoke(work: Path, installed: Path, files: dict[str, PackageFile],
          profile: UpgradeProfile, *, unmanaged: dict[str, PackageFile] | None = None,
          negative_control: bool = False) -> None:
    work = profile.launch_directory(work)
    verify(installed, files, unmanaged)
    profile.verify()
    windows = sys.platform == "win32"
    command = [str(installed / (NAME + ".exe" if windows else NAME)),
               "--smoke-test", "--verify-upgrade"]
    if not windows:
        command = ["xvfb-run", "-a", "timeout", "--kill-after=5s", "30s",
                   "env", "-u", "WAYLAND_DISPLAY", "-u", "WAYLAND_SOCKET", *command]
    limit = 30 if windows else 45
    if negative_control:
        # Exercise the installed reader independently of the Python hashes.
        # Only the backup in this separate synthetic profile is inconsistent.
        with tempfile.TemporaryDirectory(dir=work, prefix="invalid-") as directory:
            isolated = Path(directory)
            invalid = UpgradeProfile.create(isolated)
            config = invalid.home / ".config/obdium"
            shutil.copyfile(config / "preferences.json", config / "preferences.json.bak")
            # Freeze the intentional corruption before launch. A failed
            # read-only verification must not rewrite this profile either.
            invalid = UpgradeProfile(invalid.home, tuple(
                PackageFile.capture(item.source) for item in invalid.files))
            invalid.verify()
            failure = subprocess.run(command, cwd=invalid.launch_directory(isolated),
                                     env=invalid.environment(),
                                     capture_output=True, timeout=limit)
            verify_profile_rejection(failure.returncode, failure.stdout, failure.stderr)
            invalid.verify()
        verify(installed, files, unmanaged)
        profile.verify()
    result = subprocess.run(command, cwd=work, env=profile.environment(),
                            capture_output=True, timeout=limit)
    if result.returncode != 0:
        output = (result.stdout or b"") + (result.stderr or b"")
        detail = output[-4096:].decode("utf-8", errors="replace")
        raise ValueError(
            f"Native window smoke exited {result.returncode}; captured output:\n{detail}"
        )
    verify_profile_result(result.stdout, result.stderr)
    verify(installed, files, unmanaged)
    profile.verify()
    print(f"Verified native launch, payload and user profile in {installed.name}")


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


def check_debian(work: Path, files: dict[str, PackageFile], *, baseline: Path | None) -> None:
    previous_files = previous_inventory(work, files, NAME, baseline)
    profile = UpgradeProfile.create(work)
    current = build_deb(work, files, CURRENT_VERSION)
    destination = work / "Clean installation"
    subprocess.run(["dpkg-deb", "--extract", current, destination],
                   check=True, timeout=60)
    smoke(work, destination / PREFIX, files, profile, negative_control=True)

    previous = build_deb(work, previous_files, PREVIOUS_VERSION)
    manager = PrivateDpkg(work)
    manager.verify_version(None)
    manager.install(previous, PREVIOUS_VERSION)
    smoke(work, manager.installed, previous_files, profile)

    # dpkg should leave the non-empty directory behind and report it on removal.
    marker = manager.installed / "preserve.txt"
    marker.write_bytes(b"unmanaged")
    extra = {marker.name: PackageFile.capture(marker)}

    manager.reject_invalid_upgrade()
    smoke(work, manager.installed, previous_files, profile, unmanaged=extra)
    manager.install(current, CURRENT_VERSION)
    smoke(work, manager.installed, files, profile, unmanaged=extra)

    # Explicit recovery via removal and reinstall. No claim of automatic rollback.
    manager.remove()
    _verify_tree(manager.installed, extra)
    profile.verify()
    manager.install(previous, PREVIOUS_VERSION)
    smoke(work, manager.installed, previous_files, profile, unmanaged=extra)
    manager.remove()
    _verify_tree(manager.installed, extra)
    profile.verify()
    print("Private DEB install, invalid update, upgrade, recovery and removal verified")


def main() -> None:
    if sys.platform not in ("win32", "linux"):
        raise SystemExit("Only Windows and Linux are active")
    windows = sys.platform == "win32"
    baseline = None
    if sys.argv[1:]:
        if windows or sys.argv[1:] != ["--compare-baseline"]:
            raise SystemExit("Expected no arguments or --compare-baseline on Linux")
        baseline = ROOT / ".baseline"
    binary = NAME + (".exe" if windows else "")
    files = inventory(ROOT, binary)
    if windows:
        verify_windows_gui_subsystem(files[binary].source)
    with tempfile.TemporaryDirectory(prefix="obdium-native-") as directory:
        work = Path(directory).resolve(strict=True)
        if windows:
            profile = UpgradeProfile.create(work)
            smoke(work, portable(work, files), files, profile, negative_control=True)
        else:
            check_debian(work, files, baseline=baseline)


if __name__ == "__main__":
    main()
