"""Private Windows installer checks. Only run on disposable CI runners."""
from collections.abc import Callable
import os
import re
import stat
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from slint_package import (
    NAME, ROOT, PackageFile, UpgradeProfile, inventory, previous_inventory, smoke, stage_payload, verify,
)

BINARY = NAME + ".exe"


def compile_msi(work: Path, wix: Path, version: str, *, fail_upgrade: bool = False) -> Path:
    source = Path(__file__).with_name("slint-preview.wxs").resolve()
    flags = [f"-dPreviewVersion={version}"]
    if fail_upgrade:
        flags.append("-dFailUpgrade=1")
    subprocess.run([wix / "candle.exe", "-nologo", "-arch", "x64", *flags, source],
                   cwd=work, check=True, timeout=60)
    package = work / ("aborted.msi" if fail_upgrade else f"preview-{version}.msi")
    subprocess.run([wix / "light.exe", "-nologo", "-out", package,
                    "slint-preview.wixobj"], cwd=work, check=True, timeout=120)
    return package


def run_msi(work: Path, package: Path, action: str) -> None:
    """Verify Windows registration around the real installer operation."""
    from slint_windows_payload import inspect_products, verify_registration

    previous = work / "previous" / "preview-0.0.9.msi"
    interrupted = work / "aborted.msi"
    candidate = work / "preview-0.1.0.msi"
    products = inspect_products(previous, interrupted, candidate)
    if package not in products:
        raise ValueError("Unknown installation package")
    # The upgrade scenarios preserve this user-owned file. An unrelated
    # installation on the runner must never be treated as our baseline.
    upgrading = (work / "MSI installation" / "preserve.txt").exists()
    prior = package if action == "remove" else previous if action == "install" and upgrading else None
    verify_registration(products, prior)
    try:
        invoke_msi(work, package, action)
    except subprocess.CalledProcessError:
        # A failed transaction must leave precisely the same product registered.
        verify_registration(products, prior)
        if package == interrupted and action == "install":
            verify_upgrade_abort(work / "install.log")
        raise
    verify_registration(products, package if action == "install" else None)


def invoke_msi(work: Path, package: Path, action: str) -> None:
    """Use Windows Installer automation with no interactive UI or restart."""
    properties = {
        "install": 'INSTALLDIR="{}"'.format(work / "MSI installation"),
        "remove": "REMOVE=ALL",
        "admin": 'ACTION=ADMIN TARGETDIR="{}"'.format(work / "Administrative image"),
    }
    env = os.environ.copy()
    env["PREVIEW_MSI"] = str(package)
    env["PREVIEW_PROPERTIES"] = properties[action] + " REBOOT=ReallySuppress"
    env["PREVIEW_LOG"] = str(work / f"{action}.log")
    print(f"Windows Installer: {action}", flush=True)
    script = """
        $ErrorActionPreference = 'Stop'
        $installer = New-Object -ComObject WindowsInstaller.Installer
        $type = $installer.GetType()
        $type.InvokeMember('UILevel', 'SetProperty', $null, $installer, @(2))
        $type.InvokeMember('EnableLog', 'InvokeMethod', $null, $installer, @('voicewarmup', $env:PREVIEW_LOG))
        $type.InvokeMember('InstallProduct', 'InvokeMethod', $null, $installer, @($env:PREVIEW_MSI, $env:PREVIEW_PROPERTIES))
    """
    subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
                   cwd=work, env=env, check=True, timeout=90)


def verify_upgrade_abort(path: Path) -> None:
    """Require the error inside the intended action on the English runner."""
    phase = 0
    with path.open("rb") as log:
        for raw in log:
            line = raw.replace(b"\x00", b"").strip()
            if re.fullmatch(rb"Action start [^ ]+: SimulateUpgradeFailure\.", line):
                if phase:
                    raise ValueError("Repeated MSI failure action")
                phase = 1
            elif phase == 1 and b"OBDIUM_TEST_UPGRADE_ABORT" in line:
                phase = 2
            elif phase in (1, 2) and line.startswith((b"Action ended ", b"Action start ")):
                if phase != 2 or not re.fullmatch(
                    rb"Action ended [^ ]+: SimulateUpgradeFailure\. Return value 3\.", line
                ):
                    raise ValueError("Unexpected MSI action result")
                phase = 3
    if phase != 3:
        raise ValueError("Missing MSI upgrade interruption")


def check_msi(work: Path, files: dict[str, PackageFile], profile: UpgradeProfile,
              *, baseline: Path | None,
              startup: Callable[[Path, Path], None] | None = None) -> None:
    wix = Path(os.environ["WIX"]) / "bin"
    previous_files = previous_inventory(work, files, BINARY, baseline)
    earlier = work / "previous"
    stage_payload(earlier / "payload", previous_files, BINARY)
    previous = compile_msi(earlier, wix, "0.0.9")
    stage_payload(work / "payload", files, BINARY)
    interrupted = compile_msi(work, wix, "0.1.0", fail_upgrade=True)
    package = compile_msi(work, wix, "0.1.0")

    installed = work / "MSI installation"
    expected_marker = work / "expected-marker"
    expected_marker.write_bytes(b"unmanaged")
    marker = installed / "preserve.txt"
    run_msi(work, package, "install")
    try:
        smoke(work, installed, files, profile)
        if startup is not None:
            startup(work, installed / BINARY)
            verify(installed, files)
            if baseline is not None:
                from slint_windows_payload import verify_profile_transfer

                verify_profile_transfer(work, earlier / "payload", installed, previous_files, files)
    finally:
        run_msi(work, package, "remove")
    profile.verify()
    current = previous
    run_msi(work, previous, "install")
    try:
        smoke(work, installed, previous_files, profile)
        shutil.copyfile(expected_marker, marker)
        extra = {"preserve.txt": PackageFile.capture(expected_marker)}
        (work / "install.log").unlink()
        try:
            run_msi(work, interrupted, "install")
        except subprocess.CalledProcessError:
            # Also reject subprocess failures before Windows Installer ran.
            with (work / "install.log").open("rb") as log:
                if not any(b"OBDIUM_TEST_UPGRADE_ABORT" in line.replace(b"\x00", b"")
                           for line in log):
                    raise
        else:
            current = interrupted
            raise ValueError("The simulated MSI failure did not fire")
        smoke(work, installed, {**previous_files, **extra}, profile)
        run_msi(work, package, "install")
        current = package
        smoke(work, installed, {**files, **extra}, profile)
    finally:
        run_msi(work, current, "remove")
    profile.verify()
    if marker.read_bytes() != b"unmanaged" or any((installed / f).exists() for f in files):
        raise ValueError("MSI uninstall did not preserve the expected file ownership")

    image = work / "Administrative image"
    run_msi(work, package, "admin")
    binaries = list(image.rglob(BINARY))
    if len(binaries) != 1:
        raise ValueError("Expected one native executable in the MSI image")
    smoke(work, binaries[0].parent, files, profile)


def compile_nsis(work: Path, compiler: Path) -> Path:
    source = Path(__file__).with_name("slint-preview.nsi").resolve()
    subprocess.run([compiler, "/INPUTCHARSET", "UTF8", "/NOCD", source], cwd=work, check=True, timeout=120)
    return work / "preview-setup.exe"


def verify_marker(destination: Path) -> None:
    marker = destination / "preserve.txt"

    def plain(path: Path, mode: int) -> bool:
        info = path.lstat()
        return (stat.S_IFMT(info.st_mode) == mode
                and not (getattr(info, "st_file_attributes", 0) & 0x400))

    if (not plain(destination, stat.S_IFDIR)
            or list(destination.iterdir()) != [marker]
            or not plain(marker, stat.S_IFREG)
            or marker.stat().st_size != len(b"unmanaged")
            or marker.read_bytes() != b"unmanaged"):
        raise ValueError("NSIS modified user files")


def require_refusal(setup: Path, destination: Path, check: Callable[[Path], None]) -> None:
    check(destination)
    retry = subprocess.run(f'"{setup}" /S /D={destination}', executable=setup,
                           cwd=setup.parent, check=False, timeout=90)
    check(destination)
    if retry.returncode != 2:
        raise ValueError(f"NSIS returned {retry.returncode} instead of refusing the destination")


def install_nsis(work: Path, compiler: Path, files: dict[str, PackageFile]) -> Path:
    setup = compile_nsis(work, compiler)
    default = Path(os.environ["LOCALAPPDATA"]) / "OBDium Slint Preview"
    if os.path.lexists(default):
        raise ValueError("NSIS default directory is not clean")
    silent = subprocess.run([setup, "/S"], cwd=work, check=False, timeout=90)
    if silent.returncode != 2 or os.path.lexists(default):
        raise ValueError("NSIS silently selected a default destination")

    occupied = work / "Existing user files"
    occupied.mkdir()
    (occupied / "preserve.txt").write_bytes(b"unmanaged")
    require_refusal(setup, occupied, verify_marker)

    collision = work / "Existing file"
    collision.write_bytes(b"unmanaged")
    original = PackageFile.capture(collision)

    def verify_collision(path: Path) -> None:
        if PackageFile.capture(path) != original:
            raise ValueError("NSIS modified the destination file")

    require_refusal(setup, collision, verify_collision)
    if os.path.lexists(default):
        raise ValueError("NSIS redirected a file collision to the default directory")

    nested = work / "Existing folders"
    nested.mkdir()
    (nested / "data").mkdir()

    def verify_nested(path: Path) -> None:
        data = path / "data"
        if list(path.iterdir()) != [data] or not data.is_dir() or any(data.iterdir()):
            raise ValueError("NSIS modified the existing folder")

    require_refusal(setup, nested, verify_nested)
    for name in ("NSIS new directory", "NSIS installation"):
        destination = work / name
        if name == "NSIS installation":
            destination.mkdir()
        # NSIS requires an unquoted /D argument last, even for paths with spaces.
        subprocess.run(f'"{setup}" /S /D={destination}', executable=setup,
                       cwd=work, check=True, timeout=90)
        # A second install must refuse even when every existing file is identical.
        require_refusal(setup, destination, lambda path: verify(path, files))
    return destination


def main() -> None:
    if os.name != "nt" or os.environ.get("GITHUB_ACTIONS") != "true":
        raise SystemExit("Requires a disposable Windows Actions runner")
    from slint_windows_payload import measure_startup

    def installed_startup(work: Path, executable: Path) -> None:
        measure_startup(work, executable, sys.argv[1], 1)

    files = inventory(ROOT, BINARY)
    with tempfile.TemporaryDirectory(prefix="slint-install-") as directory:
        work = Path(directory)
        profile = UpgradeProfile.create(work)
        if sys.argv[1:] in (["msi"], ["msi", "--compare-baseline"]):
            baseline = ROOT / ".baseline" if len(sys.argv) == 3 else None
            check_msi(work, files, profile, baseline=baseline, startup=installed_startup)
        elif sys.argv[1:] == ["nsis"]:
            stage_payload(work / "payload", files, BINARY)
            installed = install_nsis(work, Path(os.environ["NSIS_COMPILER"]), files)
            smoke(work, installed, files, profile)
            installed_startup(work, installed / BINARY)
            verify(installed, files)
            profile.verify()
        else:
            raise SystemExit("Expected msi [--compare-baseline] or nsis")


if __name__ == "__main__":
    main()
