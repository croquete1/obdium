"""Regression tests for the native installation fixtures."""
from pathlib import Path
import os
import struct
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import unittest
from unittest.mock import patch

from scripts.ci import slint_package as package
from scripts.ci.slint_windows_payload import (
    msi_layout, startup_sample, verify_cabinet, verify_registration, verify_upgrade, verify_upgrade_tables,
)


def write_pe(path: Path, subsystem: int) -> None:
    image = bytearray(0x80 + 24 + 70)
    image[:2] = b"MZ"
    struct.pack_into("<I", image, 0x3C, 0x80)
    image[0x80:0x84] = bytes((80, 69, 0, 0))
    struct.pack_into("<H", image, 0x80 + 4 + 16, 70)
    optional_offset = 0x80 + 24
    struct.pack_into("<H", image, optional_offset, 0x20B)
    struct.pack_into("<H", image, optional_offset + 68, subsystem)
    path.write_bytes(image)

class PackageTests(unittest.TestCase):
    def test_packaged_ui_uses_inbox_windows_shell_for_startup_and_transfer(self):
        from scripts.ci import slint_windows_payload as payload

        windows = Path("Windows")
        shell = windows / "System32/WindowsPowerShell/v1.0/powershell.exe"
        with (patch.dict(os.environ, {"SystemRoot": str(windows), "PATH": ""}),
              patch.object(payload.shutil, "which", return_value=None),
              patch.dict(sys.modules, {"slint_package": package}),
              patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(
                  [], 0, stdout=b"observed")) as run):
            for previous, script in ((None, "choices"), (Path("old.exe"), "transfer")):
                output = payload.exercise_window(self.root, Path("preview.exe"), previous=previous)
                self.assertEqual(output, "observed")
                args = run.call_args.args[0]
                self.assertEqual(Path(args[0]), shell)
                self.assertEqual(args[4].name, f"slint_windows_{script}.ps1")
                self.assertEqual(args[7:], [] if previous is None else ["-PreviousExecutable", previous])
                self.assertTrue(run.call_args.kwargs["check"])
                self.assertEqual(run.call_args.kwargs["env"]["OBDIUM_TEST_PACKAGED"], "1")

    def test_msi_upgrade_removes_previous_only_inside_transaction(self):
        actions = dict(FindRelatedProducts=25, InstallInitialize=100, RemoveExistingProducts=110,
                       InstallFiles=120, InstallFinalize=130)
        verify_upgrade(actions, None, interrupted=False)
        interrupted = dict(actions, SimulateUpgradeFailure=115)
        verify_upgrade(interrupted, "WIX_UPGRADE_DETECTED", interrupted=True)
        for removal in (99, 100, 120, 131):
            with self.assertRaises(ValueError):
                verify_upgrade(dict(actions, RemoveExistingProducts=removal), None, interrupted=False)
        with self.assertRaises(ValueError):
            verify_upgrade(interrupted, None, interrupted=False)
        with self.assertRaises(ValueError):
            verify_upgrade(interrupted, "1", interrupted=True)
        with self.assertRaises(ValueError):
            verify_upgrade(actions, "WIX_UPGRADE_DETECTED", interrupted=True)

    def test_compiled_upgrade_requires_strict_ranges_and_actual_error_action(self):
        family = "{F5064123-785D-4704-9D87-8E27F96398B6}"
        older = [family, "", "0.1.0", "", "1", "", "WIX_UPGRADE_DETECTED"]
        newer = [family, "0.1.0", "", "", "2", "", "WIX_DOWNGRADE_DETECTED"]
        gate = ["NOT WIX_DOWNGRADE_DETECTED"]
        abort = [["19", "", "OBDIUM_TEST_UPGRADE_ABORT"]]
        verify_upgrade_tables("0.1.0", [newer, older], gate, abort, interrupted=True)
        verify_upgrade_tables("0.1.0", [older, newer], gate, [], interrupted=False)
        for ranges, conditions, actions in (
            ([older], gate, abort), ([older, newer], [], abort),
            ([older, newer], gate, [["51", "", abort[0][2]]]),
            ([older, newer], gate, []), ([older, newer], gate, abort * 2),
            ([older, newer[:4] + ["1"] + newer[5:]], gate, abort),
        ):
            with self.assertRaises(ValueError):
                verify_upgrade_tables("0.1.0", ranges, conditions, actions, interrupted=True)
        with self.assertRaises(ValueError):
            verify_upgrade_tables("0.1.0", [older, newer], gate, abort, interrupted=False)

    def test_upgrade_abort_requires_an_ordered_action_failure(self):
        with patch.dict(sys.modules, {"slint_package": package}):
            from scripts.ci.slint_windows_install import verify_upgrade_abort
        start = "Action start 12:00:00: SimulateUpgradeFailure.\r\n"
        marker = "OBDIUM_TEST_UPGRADE_ABORT\r\n"
        end = "Action ended 12:00:01: SimulateUpgradeFailure. Return value 3.\r\n"
        log = self.root / "install.log"
        for encoding in ("ascii", "utf-16-le"):
            log.write_bytes((start + marker + end).encode(encoding))
            verify_upgrade_abort(log)
            for invalid in (marker, start + end, marker + start + end, start + marker,
                            start + marker + end.replace("3.", "1."),
                            start + marker + end.replace("SimulateUpgradeFailure", "InstallFiles")):
                log.write_bytes(invalid.encode(encoding))
                with self.assertRaises(ValueError):
                    verify_upgrade_abort(log)

    def test_failed_upgrade_checks_registration_before_accepting_the_abort(self):
        from scripts.ci import slint_windows_payload as payload

        with patch.dict(sys.modules, {"slint_package": package, "slint_windows_payload": payload}):
            from scripts.ci import slint_windows_install as installer
            with tempfile.TemporaryDirectory() as directory:
                work = Path(directory)
                destination = work / "MSI installation"
                destination.mkdir()
                (destination / "preserve.txt").write_bytes(b"unmanaged")
                previous = work / "previous" / "preview-0.0.9.msi"
                interrupted = work / "aborted.msi"
                products = {previous: "A", interrupted: "B", work / "preview-0.1.0.msi": "C"}
                events = []

                def fail_upgrade(*args):
                    events.append("abort")
                    (work / "install.log").write_bytes(
                        b"Action start 12:00:00: SimulateUpgradeFailure.\n"
                        b"OBDIUM_TEST_UPGRADE_ABORT\n"
                        b"Action ended 12:00:01: SimulateUpgradeFailure. Return value 3.\n"
                    )
                    raise subprocess.CalledProcessError(1, "powershell.exe")

                def observe(mapping, active):
                    self.assertEqual(mapping, products)
                    events.append(active)

                with (patch.object(payload, "inspect_products", return_value=products),
                      patch.object(payload, "verify_registration", side_effect=observe),
                      patch.object(installer, "invoke_msi", side_effect=fail_upgrade)):
                    with self.assertRaises(subprocess.CalledProcessError):
                        installer.run_msi(work, interrupted, "install")
                    self.assertEqual(events, [previous, "abort", previous])

    def test_failed_registration_probe_is_not_an_installer_abort(self):
        old = Path("previous")
        with patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(1, "powershell.exe")):
            with self.assertRaisesRegex(ValueError, "registration"):
                verify_registration({old: "A"}, old)

    def test_msi_rollback_requires_only_previous_registration(self):
        import json

        old, failed, new = map(Path, ("previous", "interrupted", "current"))
        products = {old: "A", failed: "B", new: "C"}
        restored = {"A": 5, "B": -1, "C": -1}
        with patch.object(subprocess, "run") as run:
            def observe(states, related):
                run.return_value.stdout = json.dumps({"states": states, "related": related})
                verify_registration(products, old)

            observe(restored, ["A"])
            for states, related in ((dict(restored, A=-1), []), (dict(restored, B=5), ["A"]),
                                    (restored, ["A", "B"]), (restored, ["C"]), ({"A": 5}, ["A"])):
                with self.assertRaises(ValueError):
                    observe(states, related)
            run.return_value.stdout = json.dumps({"states": dict(restored, A=-1), "related": []})
            verify_registration(products, None)

    def test_transfer_requires_its_own_completed_observation(self):
        from scripts.ci import slint_windows_payload as payload

        old = self.root / "old"
        candidate = self.root / "new"
        earlier = self.root / "earlier.exe"
        earlier.write_bytes(b"earlier")
        old_files = {**self.files, self.binary: package.PackageFile.capture(earlier)}
        package.stage_payload(old, old_files, self.binary)
        package.stage_payload(candidate, self.files, self.binary)
        marker = "Verified packaged unit transfer and return\n"

        def transfer():
            payload.verify_profile_transfer(self.root, old, candidate, old_files, self.files)

        with (patch.dict(sys.modules, {"slint_package": package}),
              patch.object(payload, "exercise_window", return_value=marker) as observe):
            with self.assertRaisesRegex(ValueError, "distinct"):
                payload.verify_profile_transfer(self.root, old, old, old_files, old_files)
            observe.assert_not_called()
            transfer()
            observe.assert_called_once_with(self.root, candidate / self.binary, previous=old / self.binary)
            for invalid in ("", "Packaged restart {}\n", marker * 2, "Unverified " + marker):
                observe.return_value = invalid
                with self.assertRaisesRegex(ValueError, "transfer"):
                    transfer()
            for directory in (old, candidate):
                licence = directory / "LICENSE"
                original = licence.read_bytes()

                def alter(*args, **kwargs):
                    licence.write_bytes(b"changed")
                    return marker

                observe.side_effect = alter
                with self.assertRaises(ValueError):
                    transfer()
                licence.write_bytes(original)

    def test_reopening_requires_a_separate_observation(self):
        first = 'Packaged startup {"visible_ms":120,"settings_ms":240}'
        second = 'Packaged restart {"visible_ms":85,"settings_ms":156}'
        both = first + "\n" + second
        self.assertEqual(startup_sample(both), (120, 240))
        self.assertEqual(startup_sample(both, restart=True), (85, 156))
        for invalid in (first, second, second + "\n" + first, both + "\n" + second, both.replace("156", "30")):
            with self.assertRaises(ValueError):
                startup_sample(invalid, restart=True)

    def test_packaged_startup_requires_one_ordered_observation(self):
        row = 'Packaged startup {"visible_ms":120.5,"settings_ms":240}'
        self.assertEqual(startup_sample(row + "\nSuccess"), (120.5, 240))
        for bad in ("", row + "\n" + row, row.replace("240", "90"), row.replace("240", "NaN"),
                    row.replace("120.5", "true"), row.replace("240", "12001")):
            with self.assertRaises(ValueError):
                startup_sample(bad)

    def test_nsis_checks_files_subdirectories_empty_and_new_destinations(self):
        with patch.dict(sys.modules, {"slint_package": package}):
            from scripts.ci import slint_windows_install as installer
        setup = self.root / "setup.exe"
        files = self.files
        visits = []

        def observe(command, **kwargs):
            if command == [setup, "/S"]:
                visits.append("missing destination")
                return subprocess.CompletedProcess(command, 2)
            destination = Path(command.split(" /D=")[1])
            exists = destination.exists()
            occupied = exists and (destination.is_file() or any(destination.iterdir()))
            visits.append((exists, occupied))
            if not occupied:
                destination.mkdir(exist_ok=True)
                for name, file in files.items():
                    target = destination / name
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(file.source.read_bytes())
            return subprocess.CompletedProcess(command, 2 if occupied else 0)

        with (patch.dict(os.environ, {"LOCALAPPDATA": str(self.root)}),
              patch.object(installer, "compile_nsis", return_value=setup),
              patch.object(subprocess, "run", side_effect=observe)):
            installer.install_nsis(self.root, self.root / "compiler", files)
        self.assertEqual(visits, ["missing destination"] + [(True, True)] * 3 + [
            (False, False), (True, True), (True, False), (True, True),
        ])

    def test_nsis_refusal_checks_original_files_after_exit(self):
        with patch.dict(sys.modules, {"slint_package": package}):
            from scripts.ci.slint_windows_install import require_refusal, verify_marker
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            marker = folder / "preserve.txt"
            marker.write_bytes(b"unmanaged")
            setup = folder.parent / "setup.exe"
            with patch.object(subprocess, "run") as run:
                run.return_value.returncode = 2
                require_refusal(setup, folder, verify_marker)
                run.return_value.returncode = 0
                with self.assertRaises(ValueError):
                    require_refusal(setup, folder, verify_marker)

                def changed(*args, **kwargs):
                    marker.write_bytes(b"changed")
                    return subprocess.CompletedProcess(args, 2)

                run.side_effect = changed
                with self.assertRaisesRegex(ValueError, "modified user files"):
                    require_refusal(setup, folder, verify_marker)

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.binary = package.NAME + ".exe"
        for name in [
            "LICENSE", "backend/data/private.log",
            "experiments/slint-preview/target/release/" + self.binary,
            *("backend/data/" + item for item in package.DATA),
        ]:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture")
        self.files = package.inventory(self.root, self.binary)

    def test_windows_package_requires_the_gui_pe_subsystem(self):
        image = self.root / "valid.exe"
        write_pe(image, 2)
        package.verify_windows_gui_subsystem(image)

        write_pe(image, 3)
        with self.assertRaisesRegex(ValueError, "GUI subsystem"):
            package.verify_windows_gui_subsystem(image)

    def test_windows_pe_validation_rejects_malformed_headers(self):
        image = self.root / "malformed.exe"
        image.write_bytes(b"MZ")
        with self.assertRaisesRegex(ValueError, "header"):
            package.verify_windows_gui_subsystem(image)

        write_pe(image, 2)
        data = bytearray(image.read_bytes())
        struct.pack_into("<I", data, 0x3C, 0x7FFFFFFF)
        image.write_bytes(data)
        with self.assertRaisesRegex(ValueError, "header"):
            package.verify_windows_gui_subsystem(image)

        write_pe(image, 2)
        data = bytearray(image.read_bytes())
        struct.pack_into("<H", data, 0x80 + 24, 0xFFFF)
        image.write_bytes(data)
        with self.assertRaisesRegex(ValueError, "header"):
            package.verify_windows_gui_subsystem(image)

    def test_upgrade_profile_preserves_import_backup_units_and_recording(self):
        profile = package.UpgradeProfile.create(self.root)
        env = profile.environment()
        self.assertNotIn("OBDIUM_RESOURCE_DATA_DIR", env)
        for key in ("APPDATA", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
            self.assertTrue(Path(env[key]).is_relative_to(self.root.resolve()))
        config = Path(env["XDG_CONFIG_HOME"]) / "obdium"
        data = Path(env["XDG_DATA_HOME"]) / "com.obdium.app"
        self.assertNotEqual((config / "preferences.json").read_bytes(),
                            (config / "preferences.json.bak").read_bytes())
        for path in (config / "preferences.json", config / "preferences.json.bak",
                     config / "display-units.json", config / "ui-language.json",
                     data / "requests.json"):
            with self.subTest(file=path.name):
                original = path.read_bytes()
                path.write_bytes(original[:-1] + b"!")
                with self.assertRaises(ValueError):
                    profile.verify()
                path.unlink()
                with self.assertRaises(ValueError):
                    profile.verify()
                self.assertFalse(path.exists())
                path.write_bytes(original)
                profile.verify()

    def test_profile_never_overwrites_an_existing_home_or_follows_a_replacement(self):
        profile = package.UpgradeProfile.create(self.root)
        with self.assertRaises(FileExistsError):
            package.UpgradeProfile.create(self.root)
        profile.verify()
        if sys.platform == "linux":
            config = Path(profile.environment()["XDG_CONFIG_HOME"]) / "obdium"
            replacement = self.root / "redirected"
            config.rename(replacement)
            config.symlink_to(replacement, target_is_directory=True)
            with self.assertRaises(ValueError):
                profile.verify()

    def test_installer_alias_uses_the_same_directory_as_the_profile(self):
        profile = package.UpgradeProfile.create(self.root)
        nested = self.root / "staging"
        nested.mkdir()
        # A non-canonical spelling also occurs with Windows RUNNER~1 paths.
        self.assertEqual(profile.launch_directory(nested / ".."), self.root.resolve())
        with self.assertRaises(ValueError):
            profile.launch_directory(nested)

    def test_expected_rejection_survives_xvfb_combined_output_only_with_status_one(self):
        message = b"Synthetic upgrade profile verification failed\n"
        # xvfb-run redirects the child's stderr to stdout. Windows keeps them separate.
        for stdout, stderr in ((message, b""), (b"", message)):
            package.verify_profile_rejection(1, stdout, stderr)
        for status, stdout, stderr in (
            (0, message, b""), (2, b"", message), (1, b"", b"unrelated failure"),
            (1, message, message), (1, b"Synthetic upgrade profile verified\n", message),
            (1, message, b"Synthetic upgrade profile verified\n"),
            (1, message[:10], message[10:]),
        ):
            with self.subTest(status=status, output=stdout), self.assertRaises(ValueError):
                package.verify_profile_rejection(status, stdout, stderr)

    def test_old_binary_ignoring_the_profile_flag_cannot_pass(self):
        for result in (b"", b"Native window smoke passed\n",
                       b"Unexpected Synthetic upgrade profile verified\n",
                       b"Synthetic upgrade profile verified\n" * 2,
                       b"Synthetic upgrade profile verified\nSynthetic upgrade profile verification failed\n"):
            with self.assertRaises(ValueError):
                package.verify_profile_result(result)
        package.verify_profile_result(b"Synthetic upgrade profile verified\r\n"
                                      b"Native window smoke passed\r\n")

    def make_baseline(self):
        baseline = self.root / ".baseline"
        for item in self.files.values():
            path = baseline / item.source.relative_to(self.root)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(item.source.read_bytes())
        return baseline, baseline / self.files[self.binary].source.relative_to(self.root)

    def test_cabinet_ids_resolve_to_exact_package_destinations(self):
        rows = [
            ["preview.exe", "short.exe|obdium-slint-preview.exe", "INSTALLDIR"],
            ["data_json", "requests.json", "DataDir"],
        ]
        expected = {self.binary, "data/requests.json"}
        self.assertEqual(msi_layout(rows, expected), {
            "preview.exe": self.binary, "data_json": "data/requests.json",
        })
        for changed in (
            ["data_json", "requests.json", "INSTALLDIR"],
            ["data_json", "requests.json", "Other"],
            ["data_json", "data/requests.json", "INSTALLDIR"],
            ["preview.exe", "requests.json", "DataDir"],
            ["../bad", "requests.json", "DataDir"],
        ):
            with self.subTest(row=changed), self.assertRaises(ValueError):
                msi_layout([rows[0], changed], expected)
        for malformed in (rows[:1], rows + [["extra", "requests.json", "DataDir"]]):
            with self.assertRaises(ValueError):
                msi_layout(malformed, expected)

    def test_extracted_cabinet_must_be_flat_and_complete(self):
        cabinet = self.root / "cabinet"
        cabinet.mkdir()
        (cabinet / "file").write_bytes(b"fixture")
        verify_cabinet(cabinet, {"file"})
        with self.assertRaises(ValueError):
            verify_cabinet(cabinet, {"file", "missing"})
        (cabinet / "extra").mkdir()
        for keys in ({"file"}, {"file", "extra"}):
            with self.assertRaises(ValueError):
                verify_cabinet(cabinet, keys)

    def test_windows_zip_reopens_both_versions_with_one_profile(self):
        write_pe(self.files[self.binary].source, 2)
        self.files = package.inventory(self.root, self.binary)
        baseline, executable = self.make_baseline()
        with executable.open("ab") as stream:
            stream.write(b"old")
        (baseline / "LICENSE").write_bytes(b"old licence")
        launches = []

        def observe(work, installed, files, profile, *, negative_control):
            package.verify(installed, files)
            profile.verify()
            launches.append((installed, profile, (installed / "LICENSE").read_bytes(),
                             (installed / self.binary).read_bytes(), negative_control))

        with patch.object(package, "smoke", side_effect=observe):
            package.check_windows_zip(self.root, self.files, baseline=baseline)
        paths, profiles, licences, images, controls = zip(*launches)
        self.assertEqual(len(set(paths)), 4)
        self.assertTrue(all(profile is profiles[0] for profile in profiles))
        self.assertEqual(licences, (b"old licence", b"fixture") * 2)
        self.assertEqual(images, (executable.read_bytes(), self.files[self.binary].source.read_bytes()) * 2)
        self.assertEqual(controls, (False, True, False, False))

    def test_windows_zip_rejects_console_or_identical_baseline_before_launch(self):
        write_pe(self.files[self.binary].source, 2)
        self.files = package.inventory(self.root, self.binary)
        baseline, executable = self.make_baseline()
        with patch.object(package, "smoke") as launch:
            with self.assertRaisesRegex(ValueError, "same executable"):
                package.check_windows_zip(self.root, self.files, baseline=baseline)
            write_pe(executable, 3)
            with self.assertRaisesRegex(ValueError, "GUI subsystem"):
                package.check_windows_zip(self.root, self.files, baseline=baseline)
            launch.assert_not_called()

    def test_rejects_reusing_the_candidate_even_with_a_distinct_licence(self):
        baseline, executable = self.make_baseline()
        (baseline / "LICENSE").write_bytes(b"old licence")
        with self.assertRaisesRegex(ValueError, "same executable"):
            package.previous_inventory(self.root, self.files, self.binary, baseline)
        self.assertFalse((self.root / "previous-license").exists())
        executable.rename(executable.with_suffix(""))
        with self.assertRaisesRegex(ValueError, "invalid package input"):
            package.previous_inventory(self.root, self.files, self.binary, baseline)
        executable.touch()
        with self.assertRaisesRegex(ValueError, "invalid package input"):
            package.previous_inventory(self.root, self.files, self.binary, baseline)

    def test_installed_executable_must_change_both_ways_even_if_marker_is_correct(self):
        baseline, executable = self.make_baseline()
        executable.write_bytes(b"earlier")
        old = package.previous_inventory(self.root, self.files, self.binary, baseline)
        self.assertEqual(old["LICENSE"].source.read_bytes(), b"fixture\n")
        self.assertEqual(self.files["LICENSE"].source.read_bytes(), b"fixture")
        installed = package.portable(self.root, old)
        package.verify(installed, old)
        (installed / "LICENSE").write_bytes(b"fixture")
        with self.assertRaisesRegex(ValueError, "mismatch: " + package.NAME):
            package.verify(installed, self.files)
        (installed / self.binary).write_bytes(b"fixture")
        package.verify(installed, self.files)
        (installed / "LICENSE").write_bytes(b"fixture\n")
        with self.assertRaisesRegex(ValueError, "mismatch: " + package.NAME):
            package.verify(installed, old)
        (installed / self.binary).write_bytes(b"earlier")
        package.verify(installed, old)
        executable.write_bytes(b"changed")
        (installed / self.binary).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch: " + package.NAME):
            package.verify(installed, old)

    def test_windows_staging_separates_versions_and_rejects_changed_sources(self):
        baseline, executable = self.make_baseline()
        executable.write_bytes(b"earlier")
        (baseline / "backend/data/requests.json").write_bytes(b"old data")
        previous = package.previous_inventory(self.root, self.files, self.binary, baseline)
        payload = self.root / "payload"
        package.stage_payload(payload, previous, self.binary)
        self.assertEqual((payload / self.binary).read_bytes(), b"earlier")
        self.assertEqual((payload / "data/requests.json").read_bytes(), b"old data")
        with self.assertRaises(FileExistsError):
            package.stage_payload(payload, self.files, self.binary)
        self.assertEqual((payload / self.binary).read_bytes(), b"earlier")
        current = self.root / "current"
        package.stage_payload(current, self.files, self.binary)
        self.assertEqual((current / self.binary).read_bytes(), b"fixture")
        self.assertEqual((current / "data/requests.json").read_bytes(), b"fixture")
        executable.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch: " + package.NAME):
            package.stage_payload(self.root / "corrupted", previous, self.binary)

    def test_windows_staging_validates_paths_before_writing(self):
        files = {**self.files, "../escape": self.files["LICENSE"]}
        with self.assertRaisesRegex(ValueError, "manifest"):
            package.stage_payload(self.root / "payload", files, self.binary)
        self.assertFalse((self.root / "escape").exists())
        self.assertFalse((self.root / "payload").exists())

    def test_regular_fixture_still_distinguishes_the_previous_licence(self):
        previous = package.previous_inventory(self.root, self.files, self.binary, None)
        self.assertEqual(previous[self.binary], self.files[self.binary])
        self.assertNotEqual(previous["LICENSE"].sha256, self.files["LICENSE"].sha256)

    def test_portable_roundtrip_excludes_unrelated_files(self):
        installed = package.portable(self.root, self.files)
        package.verify(installed, self.files)
        self.assertFalse((installed / "data/private.log").exists())
        self.assertEqual((installed / self.binary).read_bytes(), b"fixture")

    def test_rejects_same_length_corruption_after_first_check(self):
        installed = package.portable(self.root, self.files)
        package.verify(installed, self.files)
        (installed / "data/model-pids.sqlite").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch"):
            package.verify(installed, self.files)

    def test_simultaneous_source_and_install_changes_do_not_redefine_the_manifest(self):
        installed = package.portable(self.root, self.files)
        package.verify(installed, self.files)
        (self.root / "LICENSE").write_bytes(b"changed")
        (installed / "LICENSE").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch"):
            package.verify(installed, self.files)

    def test_verification_does_not_depend_on_the_source_tree_after_staging(self):
        installed = package.portable(self.root, self.files)
        (self.root / "LICENSE").unlink()
        package.verify(installed, self.files)

    def test_rejects_missing_database(self):
        (self.root / "backend/data/vpic.sqlite.xz").unlink()
        with self.assertRaisesRegex(ValueError, "vpic"):
            package.inventory(self.root, self.binary)

    def test_rejects_unexpected_output(self):
        installed = package.portable(self.root, self.files)
        (installed / "settings.json").write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            package.verify(installed, self.files)

    def test_windows_installers_share_the_portable_manifest(self):
        ci = package.ROOT / "scripts/ci"
        wix = ET.parse(ci / "slint-preview.wxs")
        sources = [item.attrib["Source"] for item in wix.findall(".//{*}File")]
        nsis = (ci / "slint-preview.nsi").read_text(encoding="utf-8")
        directives = [line.strip()[6:-1] for line in nsis.splitlines()
                      if line.strip().startswith('File "')]
        expected = ["payload/" + name for name in self.files]
        for files in (sources, directives):
            self.assertCountEqual([path.replace(chr(92), "/") for path in files], expected)

    def test_debian_build_rejects_an_unexpected_or_escaping_payload_before_staging(self):
        files = dict(self.files)
        files[package.NAME] = files.pop(self.binary)
        files["../../../escape"] = files["LICENSE"]
        with self.assertRaisesRegex(ValueError, "manifest"):
            package.build_deb(self.root, files, package.CURRENT_VERSION)
        self.assertFalse((self.root / "escape").exists())

    def test_debian_build_rejects_unreviewed_version_or_path(self):
        for version in ["", "../not-a-version", "0.1.0\nDepends: test"]:
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, "version"):
                package.build_deb(self.root, self.files, version)

    def test_private_root_requires_a_new_directory_and_preserves_existing_state(self):
        root = package.create_private_root(self.root)
        status = root / "var/lib/dpkg/status"
        self.assertEqual(status.read_bytes(), b"")
        status.write_bytes(b"existing installation")
        with self.assertRaises(FileExistsError):
            package.create_private_root(self.root)
        self.assertEqual(status.read_bytes(), b"existing installation")

    def test_debian_registration_requires_the_exact_version_state_and_scope(self):
        version = "0.1.0~ci1"
        installed = f"{package.NAME}\tinstall ok installed\t{version}\n"
        package.verify_registration(installed, version)
        package.verify_registration("", None)
        for actual, expected in [
            (installed, None), ("", version), (installed, "0.0.9~ci1"),
            (installed.replace("installed", "unpacked"), version),
            (installed.replace(package.NAME, "other"), version),
            (installed + installed, version),
        ]:
            with self.subTest(actual=actual), self.assertRaisesRegex(ValueError, "registration"):
                package.verify_registration(actual, expected)

    def test_only_the_deliberately_invalid_archive_error_is_expected(self):
        diagnostic = "dpkg-deb: error: 'invalid.deb' is not a Debian format archive\n"
        package.verify_rejection(1, diagnostic)
        for status, error in [
            (0, diagnostic), (2, diagnostic), (1, "lock unavailable"),
            (1, diagnostic.replace("invalid.deb", "other.deb")),
        ]:
            with self.subTest(status=status), self.assertRaisesRegex(ValueError, "rejection"):
                package.verify_rejection(status, error)
