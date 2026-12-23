"""Private Windows installer checks. Only run on disposable CI runners."""
import os
from pathlib import Path
import shutil
import subprocess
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


def extract_msi(work: Path, package: Path) -> Path:
    image = work / "Administrative image"
    subprocess.run(["msiexec.exe", "/a", package, "/qn", "/norestart",
                    f"TARGETDIR={image}"], check=True, timeout=90, cwd=work)
    binaries = list(image.rglob(BINARY))
    if len(binaries) != 1:
        raise ValueError("Expected one native executable in the MSI image")
    return binaries[0].parent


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
    wix = Path(os.environ["WIX"]) / "bin"
    compiler = Path(os.environ["NSIS_COMPILER"])
    with tempfile.TemporaryDirectory(prefix="slint-install-") as directory:
        work = Path(directory)
        for name, source in files.items():
            target = work / "payload" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        env = os.environ.copy()
        env.pop("OBDIUM_RESOURCE_DATA_DIR", None)
        for installed in (extract_msi(work, compile_msi(work, wix)),
                          install_nsis(work, compiler)):
            verify(installed, files)
            subprocess.run([installed / BINARY, "--smoke-test"], cwd=work,
                           check=True, timeout=30, env=env)
            verify(installed, files)
            print(f"Verified native launch and payload in {installed.name}")


if __name__ == "__main__":
    main()
