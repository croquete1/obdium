"""Build and inspect Windows payloads locally. Never execute either installer."""
import argparse
import json
import math
import statistics
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from slint_package import PackageFile


UPGRADE_CODE = "{F5064123-785D-4704-9D87-8E27F96398B6}"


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


def verify_upgrade(sequence: dict[str, int], abort_condition: str | None,
                   *, interrupted: bool) -> None:
    """Removal must be rollback protected and precede the new installation."""
    steps = ["FindRelatedProducts", "InstallInitialize", "RemoveExistingProducts"]
    if interrupted:
        steps.append("SimulateUpgradeFailure")
    steps.extend(["InstallFiles", "InstallFinalize"])
    numbers = [sequence.get(step, 0) for step in steps]
    if numbers[0] <= 0 or any(a >= b for a, b in zip(numbers, numbers[1:])):
        raise ValueError("Invalid MSI upgrade sequence")
    if interrupted:
        if abort_condition != "WIX_UPGRADE_DETECTED":
            raise ValueError("Invalid simulated failure condition")
    elif "SimulateUpgradeFailure" in sequence or abort_condition is not None:
        raise ValueError("Unexpected simulated failure in normal MSI")


def verify_upgrade_tables(version: str, upgrades: list[list[str]], conditions: list[str],
                          failures: list[list[str]], *, interrupted: bool) -> None:
    """Check WiX MajorUpgrade boundaries and the actual type-19 error action."""
    # Migrate features from strictly older products. Detect newer products
    # without removing them. Neither range may include the current version.
    expected = [
        [UPGRADE_CODE, "", version, "", "1", "", "WIX_UPGRADE_DETECTED"],
        [UPGRADE_CODE, version, "", "", "2", "", "WIX_DOWNGRADE_DETECTED"],
    ]
    if sorted(upgrades) != expected or "NOT WIX_DOWNGRADE_DETECTED" not in conditions:
        raise ValueError("Invalid MSI upgrade or downgrade protection")
    required = [["19", "", "OBDIUM_TEST_UPGRADE_ABORT"]] if interrupted else []
    if failures != required:
        raise ValueError("Unexpected MSI failure action")


def inspect_upgrade(package: Path, version: str, *, interrupted: bool = False) -> str:
    script = """
        $ErrorActionPreference = 'Stop'
        $db = (New-Object -ComObject WindowsInstaller.Installer).OpenDatabase($env:PREVIEW_MSI, 0)
        $props = @{}
        $view = $db.OpenView('SELECT Property,Value FROM Property')
        $view.Execute()
        while ($r = $view.Fetch()) { $props[$r.StringData(1)] = $r.StringData(2) }
        $actions = @{}
        $condition = $null
        $view = $db.OpenView('SELECT Action,Condition,Sequence FROM InstallExecuteSequence')
        $view.Execute()
        while ($r = $view.Fetch()) {
            $actions[$r.StringData(1)] = $r.IntegerData(3)
            if ($r.StringData(1) -ceq 'SimulateUpgradeFailure') { $condition = $r.StringData(2) }
        }
        $ranges = @()
        $view = $db.OpenView('SELECT UpgradeCode,VersionMin,VersionMax,Language,Attributes,Remove,ActionProperty FROM Upgrade')
        $view.Execute()
        while ($r = $view.Fetch()) {
            $ranges += ,@(1..7 | ForEach-Object { $r.StringData($_) })
        }
        $conditions = @()
        $view = $db.OpenView('SELECT Condition FROM LaunchCondition')
        $view.Execute()
        while ($r = $view.Fetch()) { $conditions += $r.StringData(1) }
        $failures = @()
        $view = $db.OpenView('SELECT Name FROM _Tables')
        $view.Execute()
        while ($r = $view.Fetch()) {
            if ($r.StringData(1) -ceq 'CustomAction') {
                $custom = $db.OpenView('SELECT Action,Type,Source,Target FROM CustomAction')
                $custom.Execute()
                while ($row = $custom.Fetch()) {
                    if ($row.StringData(1) -ceq 'SimulateUpgradeFailure') {
                        $failures += ,@($row.StringData(2), $row.StringData(3), $row.StringData(4))
                    }
                }
            }
        }
        @{ upgrades=$ranges; conditions=$conditions; failures=$failures
           sequence=$actions; abort_condition=$condition; version=$props.ProductVersion
           family=$props.UpgradeCode; product=$props.ProductCode } | ConvertTo-Json -Depth 4 -Compress
    """
    result = subprocess.run(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
        env=dict(os.environ, PREVIEW_MSI=str(package)), stdout=subprocess.PIPE,
        check=True, timeout=30,
    )
    data = json.loads(result.stdout)
    if (data["version"] != version
            or data["family"] != UPGRADE_CODE
            or not re.fullmatch(r"[{][A-F0-9]{8}(?:-[A-F0-9]{4}){3}-[A-F0-9]{12}[}]", data["product"])):
        raise ValueError("Unexpected MSI identity")
    verify_upgrade(data["sequence"], data["abort_condition"], interrupted=interrupted)
    verify_upgrade_tables(version, data["upgrades"], data["conditions"], data["failures"],
                          interrupted=interrupted)
    return data["product"]


def inspect_products(previous: Path, aborted: Path, candidate: Path) -> dict[Path, str]:
    products = {
        previous: inspect_upgrade(previous, "0.0.9"),
        aborted: inspect_upgrade(aborted, "0.1.0", interrupted=True),
        candidate: inspect_upgrade(candidate, "0.1.0"),
    }
    if len(set(products.values())) != 3:
        raise ValueError("Reused MSI product identity")
    return products


def verify_registration(products: dict[Path, str], installed: Path | None) -> None:
    """Check MSI product state independently of the files left on disk."""
    script = """
        $ErrorActionPreference = 'Stop'
        $installer = New-Object -ComObject WindowsInstaller.Installer
        $states = @{}
        foreach ($code in $env:PREVIEW_PRODUCTS.Split(',')) {
            $states[$code] = $installer.ProductState($code)
        }
        $related = @($installer.RelatedProducts($env:PREVIEW_FAMILY))
        @{ states=$states; related=$related } | ConvertTo-Json -Compress
    """
    try:
        result = subprocess.run(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
            env=dict(os.environ, PREVIEW_PRODUCTS=",".join(products.values()), PREVIEW_FAMILY=UPGRADE_CODE),
            check=True, stdout=subprocess.PIPE, timeout=30,
        )
    except subprocess.CalledProcessError as error:
        # A failed check must not look like the expected installer failure.
        raise ValueError("Cannot verify Windows Installer registration") from error
    report = json.loads(result.stdout)
    # INSTALLSTATE_DEFAULT (5) is installed. Require UNKNOWN (-1) for
    # every other product, including the deliberately interrupted one.
    expected = {code: 5 if package == installed else -1 for package, code in products.items()}
    related = [] if installed is None else [products[installed]]
    if report != {"states": expected, "related": related}:
        raise ValueError("Unexpected Windows Installer registration")


def startup_sample(output: str, *, restart: bool = False) -> tuple[float, float]:
    prefix = "Packaged restart " if restart else "Packaged startup "
    rows = [line[len(prefix):] for line in output.splitlines() if line.startswith(prefix)]
    if len(rows) != 1:
        raise ValueError("Expected one packaged startup")
    if restart and (output.count("Packaged startup ") != 1
                    or output.index("Packaged startup ") > output.index(prefix)):
        raise ValueError("Restart must follow the first launch")
    data = json.loads(rows[0])
    window, settings = data["visible_ms"], data["settings_ms"]
    if (not all(type(t) in (float, int) and math.isfinite(t) for t in (window, settings))
            or not 0 < window <= settings <= 12000):
        raise ValueError("Invalid startup observation")
    return window, settings


def exercise_window(work: Path, executable: Path, *, previous: Path | None = None) -> str:
    """Observe UI Automation in an isolated profile using bundled resources."""
    import slint_package as portable

    script = "slint_windows_choices.ps1" if previous is None else "slint_windows_transfer.ps1"
    choices = portable.ROOT / "scripts/tests" / script
    # The disposable Windows Server image ships Windows PowerShell, without pwsh on PATH.
    shell = shutil.which("pwsh.exe") or (
        Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    )
    command = [shell, "-NoProfile", "-NonInteractive", "-File", choices, "-Executable", executable]
    if previous is not None:
        command.extend(["-PreviousExecutable", previous])
    result = subprocess.run(
        command, env=dict(os.environ, TEMP=str(work), TMP=str(work), OBDIUM_TEST_PACKAGED="1"),
        stdout=subprocess.PIPE, check=True, timeout=180,
    )
    return result.stdout.decode("utf-8")


def verify_profile_transfer(work: Path, previous: Path, candidate: Path,
                            old_files: dict[str, "PackageFile"], new_files: dict[str, "PackageFile"]) -> None:
    from slint_package import NAME, verify

    binary = NAME + ".exe"
    if old_files[binary].sha256 == new_files[binary].sha256:
        raise ValueError("Profile transfer requires distinct executables")
    verify(previous, old_files)
    verify(candidate, new_files)
    output = exercise_window(work, candidate / binary, previous=previous / binary)
    if output.splitlines().count("Verified packaged unit transfer and return") != 1:
        raise ValueError("Missing or repeated profile transfer observation")
    verify(previous, old_files)
    verify(candidate, new_files)
    print(f"Verified saved units across versions and back: {candidate.name}", flush=True)


def measure_startup(work: Path, executable: Path, label: str, count: int) -> None:
    samples = []
    restarts = []
    for _ in range(count):
        output = exercise_window(work, executable)
        samples.append(startup_sample(output))
        restarts.append(startup_sample(output, restart=True))
        print(f"{label} window/settings ms: {samples[-1]} restart {restarts[-1]}", flush=True)
    for phase, rows in (("initial", samples), ("restart", restarts)):
        print(f"{label} {phase} median window/settings ms: "
              f"{[statistics.median(column) for column in zip(*rows)]}")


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

    parser = argparse.ArgumentParser()
    parser.add_argument("--samples", type=int, choices=range(1, 11), default=1)
    parser.add_argument("--compare-baseline", action="store_true")
    args = parser.parse_args()
    binary = builders.BINARY
    files = portable.inventory(portable.ROOT, binary)
    portable.verify_windows_gui_subsystem(files[binary].source)
    extractor = tool("EXTRACTOR")
    with tempfile.TemporaryDirectory(prefix="slint payload ") as directory:
        work = Path(directory).resolve(strict=True)
        profile = portable.UpgradeProfile.create(work)
        portable.stage_payload(work / "payload", files, binary)
        wix = tool("WIXBIN")
        earlier = work / "previous"
        baseline = portable.ROOT / ".baseline" if args.compare_baseline else None
        previous_files = portable.previous_inventory(work, files, binary, baseline)
        portable.stage_payload(earlier / "payload", previous_files, binary)
        previous = builders.compile_msi(earlier, wix, "0.0.9")
        aborted = builders.compile_msi(work, wix, "0.1.0", fail_upgrade=True)
        msi = builders.compile_msi(work, wix, "0.1.0")
        products = inspect_products(previous, aborted, msi)
        verify_registration(products, None)
        nsis = builders.compile_nsis(work, tool("NSIS_COMPILER"))
        previous_payload = None
        for package in (previous, aborted, msi, nsis):
            expected = previous_files if package == previous else files
            extracted = work / package.stem
            subprocess.run([extractor, "x", "-y", "-o" + str(extracted), package],
                           cwd=work, check=True, timeout=120)
            if package.suffix == ".msi":
                layout = read_layout(package, set(expected))
                verify_cabinet(extracted, set(layout))
                payload = work / (package.stem + " payload")
                portable.stage_payload(payload, {
                    name: portable.PackageFile.capture(extracted / key)
                    for key, name in layout.items()
                }, binary)
            else:
                payload = extracted
            portable.verify(payload, expected)
            if package == previous and args.compare_baseline:
                previous_payload = payload
                portable.smoke(work, payload, previous_files, profile)
                portable.verify(payload, previous_files)
            if package in (previous, aborted):
                print(f"Verified upgrade fixture {package.name}: {portable.digest(package).hex()}")
                continue
            portable.smoke(work, payload, files, profile, negative_control=True)
            if args.compare_baseline:
                if previous_payload is None:
                    raise ValueError("Previous MSI payload was not verified")
                verify_profile_transfer(work, previous_payload, payload, previous_files, files)
            measure_startup(work, payload / binary, package.name, args.samples)
            portable.verify(payload, files)
            profile.verify()
            print(f"Verified extracted {package.name}: {portable.digest(package).hex()}")
        verify_registration(products, None)


if __name__ == "__main__":
    main()
