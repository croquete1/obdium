"""Build and inspect Windows payloads locally. Never execute either installer."""
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile


def msi_layout(records: list[list[str]], expected: set[str]) -> dict[str, str]:
    """Resolve cabinet IDs through the MSI File and Component tables."""
    layout = {}
    for key, name, directory in records:
        if not re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_.]{0,71}", key) or key in layout:
            raise ValueError("Invalid or duplicate MSI file identifier")
        if directory not in ("INSTALLDIR", "DataDir"):
            raise ValueError("Unexpected MSI destination")
        filename = name.split("|")[-1]
        if "/" in filename or "\\" in filename:
            raise ValueError("Unexpected MSI filename")
        layout[key] = ("data/" if directory == "DataDir" else "") + filename
    if len(layout) != len(expected) or set(layout.values()) != expected:
        raise ValueError("Unexpected MSI file layout")
    return layout


def verify_cabinet(directory: Path, keys: set[str]) -> None:
    # MSI stores flat File identifiers, not the installed filenames.
    # Check the extraction before mapping it into the normal manifest.
    def ordinary(path: Path, kind: int) -> bool:
        info = path.lstat()
        return (stat.S_IFMT(info.st_mode) == kind
                and not (getattr(info, "st_file_attributes", 0) & 0x400))

    if not ordinary(directory, stat.S_IFDIR):
        raise ValueError("Invalid cabinet directory")
    entries = list(directory.iterdir())
    if ({entry.name for entry in entries} != keys
            or not all(ordinary(entry, stat.S_IFREG) for entry in entries)):
        raise ValueError("Unexpected cabinet contents")


def read_layout(package: Path, expected: set[str]) -> dict[str, str]:
    script = """
        $ErrorActionPreference = 'Stop'
        $installer = New-Object -ComObject WindowsInstaller.Installer
        $db = $installer.OpenDatabase($env:PREVIEW_MSI, 0)
        $folder = $db.OpenView("SELECT Directory_Parent,DefaultDir FROM Directory WHERE Directory='DataDir'")
        $folder.Execute()
        $data = $folder.Fetch()
        if ($data.StringData(1) -cne 'INSTALLDIR' -or $data.StringData(2) -cne 'data') {
            throw 'Unexpected MSI data directory'
        }
        $view = $db.OpenView('SELECT File.File,File.FileName,Component.Directory_ FROM File,Component WHERE File.Component_ = Component.Component')
        $view.Execute()
        $rows = @()
        while ($record = $view.Fetch()) {
            $rows += ,@($record.StringData(1), $record.StringData(2), $record.StringData(3))
        }
        ConvertTo-Json -InputObject $rows -Compress
    """
    result = subprocess.run(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
        env=dict(os.environ, PREVIEW_MSI=str(package)), stdout=subprocess.PIPE,
        check=True, timeout=30,
    )
    return msi_layout(json.loads(result.stdout), expected)


def main() -> None:
    if os.name != "nt":
        raise SystemExit("Requires Windows")
    import slint_package as portable
    import slint_windows_install as builders

    def tool(name: str) -> Path:
        path = Path(os.environ[name])
        if not path.is_absolute():
            raise ValueError(f"{name} must be absolute")
        return path.resolve(strict=True)

    binary = builders.BINARY
    files = portable.inventory(portable.ROOT, binary)
    portable.verify_windows_gui_subsystem(files[binary].source)
    extractor = tool("EXTRACTOR")
    with tempfile.TemporaryDirectory(prefix="slint payload ") as directory:
        work = Path(directory).resolve(strict=True)
        profile = portable.UpgradeProfile.create(work)
        portable.stage_payload(work / "payload", files, binary)
        msi = builders.compile_msi(work, tool("WIXBIN"), "0.1.0")
        nsis = builders.compile_nsis(work, tool("NSIS_COMPILER"))
        layout = read_layout(msi, set(files))
        for package in (msi, nsis):
            extracted = work / package.stem
            subprocess.run([extractor, "x", "-y", "-o" + str(extracted), package],
                           cwd=work, check=True, timeout=120)
            if package == msi:
                verify_cabinet(extracted, set(layout))
                payload = work / "MSI payload"
                portable.stage_payload(payload, {
                    name: portable.PackageFile.capture(extracted / key)
                    for key, name in layout.items()
                }, binary)
            else:
                payload = extracted
            portable.verify(payload, files)
            portable.smoke(work, payload, files, profile, negative_control=True)
            # Observe the real window and Settings control in a separate,
            # empty profile with no checkout resource override.
            choices = portable.ROOT / "scripts/tests/slint_windows_choices.ps1"
            subprocess.run(
                ["pwsh.exe", "-NoProfile", "-NonInteractive", "-File", choices,
                 "-Executable", payload / binary],
                env=dict(os.environ, TEMP=str(work), TMP=str(work), OBDIUM_TEST_PACKAGED="1"),
                check=True, timeout=180,
            )
            portable.verify(payload, files)
            profile.verify()
            print(f"Verified extracted {package.name}: {portable.digest(package).hex()}")


if __name__ == "__main__":
    main()
