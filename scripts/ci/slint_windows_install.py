"""Private Windows installer checks. Only run on disposable CI runners."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from slint_package import NAME, ROOT, PackageFile, inventory, verify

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


def smoke(work: Path, installed: Path, files: dict[str, PackageFile]) -> None:
    env = os.environ.copy()
    env.pop("OBDIUM_RESOURCE_DATA_DIR", None)
    verify(installed, files)
    subprocess.run([installed / BINARY, "--smoke-test"], cwd=work,
                   check=True, timeout=30, env=env)
    verify(installed, files)
    print(f"Verified native launch and payload in {installed.name}")


def check_msi(work: Path, files: dict[str, PackageFile]) -> None:
    wix = Path(os.environ["WIX"]) / "bin"
    # Distinguish the old payload without touching any tracked resource.
    old_license = work / "previous-license"
    old_license.write_bytes(files["LICENSE"].source.read_bytes() + b"\n")
    old_entry = PackageFile.capture(old_license)
    staged = work / "payload/LICENSE"
    shutil.copyfile(old_license, staged)
    previous = compile_msi(work, wix, "0.0.9")
    shutil.copyfile(files["LICENSE"].source, staged)
    interrupted = compile_msi(work, wix, "0.1.0", fail_upgrade=True)
    package = compile_msi(work, wix, "0.1.0")

    installed = work / "MSI installation"
    expected_marker = work / "expected-marker"
    expected_marker.write_bytes(b"unmanaged")
    marker = installed / "preserve.txt"
    run_msi(work, package, "install")
    try:
        smoke(work, installed, files)
    finally:
        run_msi(work, package, "remove")
    current = previous
    run_msi(work, previous, "install")
    try:
        verify(installed, {**files, "LICENSE": old_entry})
        shutil.copyfile(expected_marker, marker)
        expected = {**files, "preserve.txt": PackageFile.capture(expected_marker)}
        (work / "install.log").unlink()
        try:
            run_msi(work, interrupted, "install")
        except subprocess.CalledProcessError:
            with (work / "install.log").open("rb") as log:
                if not any(b"OBDIUM_TEST_UPGRADE_ABORT" in line.replace(b"\x00", b"")
                           for line in log):
                    raise
        else:
            current = interrupted
            raise ValueError("The simulated MSI failure did not fire")
        smoke(work, installed, {**expected, "LICENSE": old_entry})
        run_msi(work, package, "install")
        current = package
        smoke(work, installed, expected)
    finally:
        run_msi(work, current, "remove")
    if marker.read_bytes() != b"unmanaged" or any((installed / f).exists() for f in files):
        raise ValueError("MSI uninstall did not preserve the expected file ownership")

    image = work / "Administrative image"
    run_msi(work, package, "admin")
    binaries = list(image.rglob(BINARY))
    if len(binaries) != 1:
        raise ValueError("Expected one native executable in the MSI image")
    smoke(work, binaries[0].parent, files)


def install_nsis(work: Path, compiler: Path) -> Path:
    source = Path(__file__).with_name("slint-preview.nsi").resolve()
    subprocess.run([compiler, "/NOCD", source], cwd=work, check=True, timeout=120)
    destination = work / "NSIS installation"
    # NSIS requires an unquoted /D argument last, even for paths with spaces.
    setup = work / "preview-setup.exe"
    subprocess.run(f'"{setup}" /S /D={destination}', executable=setup,
                   cwd=work, check=True, timeout=90)
    # A second install must refuse even when every existing file is identical.
    retry = subprocess.run(f'"{setup}" /S /D={destination}', executable=setup,
                           cwd=work, check=False, timeout=90)
    if retry.returncode != 2:
        raise ValueError("NSIS did not reject an occupied destination")
    return destination


def main() -> None:
    if os.name != "nt" or os.environ.get("GITHUB_ACTIONS") != "true":
        raise SystemExit("Requires a disposable Windows Actions runner")
    files = inventory(ROOT, BINARY)
    with tempfile.TemporaryDirectory(prefix="slint-install-") as directory:
        work = Path(directory)
        for name, item in files.items():
            target = work / "payload" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(item.source, target)
        if sys.argv[1:] == ["msi"]:
            check_msi(work, files)
        elif sys.argv[1:] == ["nsis"]:
            smoke(work, install_nsis(work, Path(os.environ["NSIS_COMPILER"])), files)
        else:
            raise SystemExit("Expected msi or nsis")


if __name__ == "__main__":
    main()
