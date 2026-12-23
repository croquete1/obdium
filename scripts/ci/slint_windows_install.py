"""Private Windows installer checks. Only run on disposable CI runners."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from slint_package import NAME, inventory, ROOT, verify

BINARY = NAME + ".exe"


def compile_msi(work: Path, wix: Path) -> Path:
    source = Path(__file__).with_name("slint-preview.wxs").resolve()
    subprocess.run([wix / "candle.exe", "-nologo", "-arch", "x64", source],
                   cwd=work, check=True, timeout=60)
    package = work / "preview.msi"
    subprocess.run([wix / "light.exe", "-nologo", "-out", package,
                    "slint-preview.wixobj"], cwd=work, check=True, timeout=120)
    return package


def run_msi(work: Path, package: Path, operation: str, *properties: str) -> None:
    log = work / {"/a": "admin.log", "/i": "install.log", "/x": "remove.log"}[operation]
    executable = Path(os.environ["SystemRoot"]) / "System32/msiexec.exe"
    try:
        subprocess.run([executable, operation, package, "/qn", "/norestart",
                        "/l*v!", log, *properties], check=True, timeout=90, cwd=work)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        # MSI properties can contain environment data. Print only action identifiers.
        if log.exists():
            actions = [line.split(": ")[-1].split(".")[0] for line in
                       log.read_text(encoding="utf-16-le", errors="replace").splitlines()
                       if line.startswith("Action start ")]
            print("Last MSI actions:", [a for a in actions[-5:] if a.isidentifier()])
        raise


def smoke(work: Path, installed: Path, files: dict[str, Path]) -> None:
    env = os.environ.copy()
    env.pop("OBDIUM_RESOURCE_DATA_DIR", None)
    verify(installed, files)
    subprocess.run([installed / BINARY, "--smoke-test"], cwd=work,
                   check=True, timeout=30, env=env)
    verify(installed, files)
    print(f"Verified native launch and payload in {installed.name}")


def check_msi(work: Path, files: dict[str, Path]) -> None:
    package = compile_msi(work, Path(os.environ["WIX"]) / "bin")
    installed = work / "MSI installation"
    run_msi(work, package, "/i", f"INSTALLDIR={installed}")
    try:
        smoke(work, installed, files)
        marker = installed / "preserve.txt"
        marker.write_bytes(b"unmanaged")
    finally:
        run_msi(work, package, "/x")
    if marker.read_bytes() != b"unmanaged" or any((installed / f).exists() for f in files):
        raise ValueError("MSI uninstall did not preserve the expected file ownership")

    image = work / "Administrative image"
    run_msi(work, package, "/a", f"TARGETDIR={image}")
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
        for name, source in files.items():
            target = work / "payload" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        if sys.argv[1:] == ["msi"]:
            check_msi(work, files)
        elif sys.argv[1:] == ["nsis"]:
            smoke(work, install_nsis(work, Path(os.environ["NSIS_COMPILER"])), files)
        else:
            raise SystemExit("Expected msi or nsis")


if __name__ == "__main__":
    main()
