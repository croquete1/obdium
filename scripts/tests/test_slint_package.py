"""Regression tests for the native installation fixtures."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import unittest
from unittest.mock import patch

from scripts.ci import slint_package as package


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


def write_payload(directory: Path, files: dict[str, package.PackageFile]) -> None:
    for name, item in files.items():
        target = directory / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(item.source.read_bytes())


def verified_window(command, **_options) -> subprocess.CompletedProcess:
    return subprocess.CompletedProcess(
        command, 0, package.PROFILE_VERIFIED + b"\n" + package.WINDOW_VERIFIED + b"\n", b"")


def load_windows_installer():
    """Load the CI script with the same package module that these tests patch."""
    path = package.ROOT / "scripts/ci/slint_windows_install.py"
    spec = importlib.util.spec_from_file_location("slint_windows_install", path)
    module = importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules, {"slint_package": package}):
        spec.loader.exec_module(module)
    return module


class PackageTests(unittest.TestCase):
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

    def test_slint_keeps_the_tauri_user_data_identifier(self):
        legacy_config = json.loads(
            (package.ROOT / "backend/tauri.conf.json").read_text(encoding="utf-8")
        )
        rust_paths = (package.ROOT / "backend/core/src/runtime_paths.rs").read_text(
            encoding="utf-8"
        )
        self.assertEqual(package.APP_IDENTIFIER, legacy_config["identifier"])
        self.assertIn(
            f'const APPLICATION_ID: &str = "{legacy_config["identifier"]}";',
            rust_paths,
        )
        self.assertIn('const REQUESTS_LOG: &str = "requests.json";', rust_paths)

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
        data = Path(env["XDG_DATA_HOME"]) / package.APP_IDENTIFIER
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

    def test_profile_rejects_split_data_and_unexpected_persistent_files(self):
        profile = package.UpgradeProfile.create(self.root)
        env = profile.environment()
        config = Path(env["XDG_CONFIG_HOME"])
        data = Path(env["XDG_DATA_HOME"])
        # Existing seeded files can remain byte-for-byte identical while a
        # new build starts writing settings or recordings in a second root.
        for parent, name in ((config / "obdium", "preferences.json.new"),
                             (data / package.APP_IDENTIFIER, "requests-new.json")):
            with self.subTest(name=name):
                extra = parent / name
                extra.write_bytes(b"fixture")
                with self.assertRaises(ValueError):
                    profile.verify()
                extra.unlink()
                profile.verify()
        duplicate = data / "different-fixture-id"
        duplicate.mkdir()
        (duplicate / "requests.json").write_bytes(b"fixture")
        with self.assertRaises(ValueError):
            profile.verify()
        (duplicate / "requests.json").unlink()
        # Even an empty unexpected persistent directory shows path drift.
        with self.assertRaises(ValueError):
            profile.verify()
        duplicate.rmdir()
        profile.verify()
        # Non-persistent cache is outside this read-only data inventory.
        cache = Path(env["XDG_CACHE_HOME"])
        cache.mkdir()
        (cache / "cache-fixture").write_bytes(b"cache")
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

    def test_smoke_success_requires_both_markers_without_contradictory_stderr(self):
        okay = b"Synthetic upgrade profile verified\n"
        window = b"Native window smoke passed: synthetic fixture\n"
        rejected = b"Synthetic upgrade profile verification failed\n"
        for stdout, stderr in ((okay, b""), (window + okay, b""),
                               (okay + window + window, b""),
                               (okay + window, rejected), (okay + window, okay),
                               (okay + window, window), (okay, window)):
            with self.subTest(stdout=stdout, stderr=stderr), self.assertRaises(ValueError):
                package.verify_profile_result(stdout, stderr)
        package.verify_profile_result(okay + window, b"unrelated benign output\n")

    def test_smoke_rejects_success_without_window_or_with_contradictory_output(self):
        installed = package.portable(self.root, self.files)
        profile = package.UpgradeProfile.create(self.root)
        okay = b"Synthetic upgrade profile verified\n"
        window = b"Native window smoke passed: synthetic fixture\n"
        rejected = b"Synthetic upgrade profile verification failed\n"
        for stdout, stderr in ((okay, b""), (window + okay, b""),
                               (okay + window, rejected), (okay + window, okay)):
            result = subprocess.CompletedProcess(args=[], returncode=0, stdout=stdout, stderr=stderr)
            with self.subTest(stdout=stdout, stderr=stderr), patch.object(
                    package.subprocess, "run", return_value=result) as run:
                with self.assertRaises(ValueError):
                    package.smoke(self.root, installed, self.files, profile)
                run.assert_called_once()

    def test_negative_smoke_preserves_invalid_profile_after_rejection(self):
        installed = package.portable(self.root, self.files)
        profile = package.UpgradeProfile.create(self.root)
        def run(_command, *, cwd, **_kwargs):
            if cwd != self.root.resolve():
                path = cwd / "test home" / ".config" / "obdium" / "preferences.json"
                path.write_bytes(b"unexpected mutation")
                return subprocess.CompletedProcess(args=[], returncode=1, stdout=b"",
                    stderr=b'Error: Custom { kind: Other, error: "Synthetic upgrade profile verification failed" }\n')
            return subprocess.CompletedProcess(args=[], returncode=0,
                stdout=b"Synthetic upgrade profile verified\nNative window smoke passed: synthetic fixture\n",
                stderr=b"")
        with patch.object(package.subprocess, "run", side_effect=run) as process:
            with self.assertRaises(ValueError):
                package.smoke(self.root, installed, self.files, profile, negative_control=True)
            process.assert_called_once()
        profile.verify()

    def test_smoke_accepts_explicit_negative_then_positive_when_profiles_stay_unchanged(self):
        installed = package.portable(self.root, self.files)
        profile = package.UpgradeProfile.create(self.root)
        def run(_command, *, cwd, **_kwargs):
            if cwd != self.root.resolve():
                config = cwd / "test home" / ".config" / "obdium"
                self.assertEqual((config / "preferences.json").read_bytes(),
                                 (config / "preferences.json.bak").read_bytes())
                return subprocess.CompletedProcess(args=[], returncode=1, stdout=b"",
                    stderr=b'Error: Custom { kind: Other, error: "Synthetic upgrade profile verification failed" }\n')
            return subprocess.CompletedProcess(args=[], returncode=0,
                stdout=b"Synthetic upgrade profile verified\nNative window smoke passed: synthetic fixture\n",
                stderr=b"")
        with patch.object(package.subprocess, "run", side_effect=run) as process:
            package.smoke(self.root, installed, self.files, profile, negative_control=True)
            self.assertEqual(process.call_count, 2)
        profile.verify()

    def test_negative_profile_requires_an_exact_rejection_not_a_substring(self):
        message = b"Synthetic upgrade profile verification failed"
        rust_error = b'Error: Custom { kind: Other, error: "' + message + b'" }\n'
        package.verify_profile_rejection(1, b"", rust_error)
        package.verify_profile_rejection(1, rust_error, b"")
        for stdout, stderr in ((b"prefix " + message + b" suffix\n", b""),
                               (rust_error, b"duplicate " + message),
                               (rust_error, b"Native window smoke passed: unexpected\n")):
            with self.subTest(stdout=stdout, stderr=stderr), self.assertRaises(ValueError):
                package.verify_profile_rejection(1, stdout, stderr)

    def make_baseline(self):
        baseline = self.root / ".baseline"
        for item in self.files.values():
            path = baseline / item.source.relative_to(self.root)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(item.source.read_bytes())
        return baseline, baseline / self.files[self.binary].source.relative_to(self.root)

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

    def test_package_verifier_rejects_empty_extra_directories(self):
        installed = package.portable(self.root, self.files)
        for extra in (installed / "unexpected", installed / "data/empty"):
            with self.subTest(extra=extra.name):
                extra.mkdir()
                try:
                    with self.assertRaisesRegex(ValueError, "Unexpected"):
                        package.verify(installed, self.files)
                finally:
                    extra.rmdir()
                package.verify(installed, self.files)

    def test_package_verifier_rejects_redirected_root_without_following_it(self):
        installed = package.portable(self.root, self.files)
        redirected = self.root / "redirected-package"
        if sys.platform == "win32":
            result = subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J",
                                     str(redirected), str(installed)],
                                    capture_output=True, timeout=15)
            if result.returncode != 0:
                self.skipTest("Could not create a disposable Windows junction")
            self.addCleanup(redirected.rmdir)
            self.assertTrue(redirected.is_junction())
        else:
            redirected.symlink_to(installed, target_is_directory=True)
            self.addCleanup(redirected.unlink)
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            package.verify(redirected, self.files)
        package.verify(installed, self.files)

    def test_portable_rejects_invalid_manifest_before_creating_artifacts(self):
        for name in ("../escape", "data/unexpected", "data"):
            with self.subTest(name=name):
                with tempfile.TemporaryDirectory(dir=self.root) as directory:
                    work = Path(directory)
                    files = {**self.files, name: self.files["LICENSE"]}
                    with self.assertRaisesRegex(ValueError, "manifest"):
                        package.portable(work, files)
                    self.assertFalse((work / (package.NAME + ".zip")).exists())
                    self.assertFalse((work / "Portable installation").exists())

    def test_portable_does_not_overwrite_existing_installation(self):
        installed = self.root / "Portable installation"
        installed.mkdir()
        marker = installed / "LICENSE"
        marker.write_bytes(b"existing fixture data")
        with self.assertRaises(FileExistsError):
            package.portable(self.root, self.files)
        self.assertEqual(marker.read_bytes(), b"existing fixture data")
        self.assertFalse((self.root / (package.NAME + ".zip")).exists())

    def test_portable_rejects_changed_source_before_reporting_installation(self):
        self.files["LICENSE"].source.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "mismatch"):
            package.portable(self.root, self.files)
        self.assertFalse((self.root / (package.NAME + ".zip")).exists())
        self.assertFalse((self.root / "Portable installation").exists())

    def test_portable_verifies_extracted_bytes_after_packing(self):
        licence = self.files["LICENSE"].source
        original = licence.read_bytes()
        original_write = package.zipfile.ZipFile.write

        def mutate_during_pack(archive, filename, arcname=None, *args, **kwargs):
            if arcname != "LICENSE":
                return original_write(archive, filename, arcname, *args, **kwargs)
            licence.write_bytes(b"changed during packing")
            try:
                return original_write(archive, filename, arcname, *args, **kwargs)
            finally:
                licence.write_bytes(original)

        with patch.object(package.zipfile.ZipFile, "write", mutate_during_pack):
            with self.assertRaisesRegex(ValueError, "mismatch"):
                package.portable(self.root, self.files)
        self.assertEqual(licence.read_bytes(), original)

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

    def test_debian_sequence_keeps_an_unmanaged_file_through_update_and_removal(self):
        files = dict(self.files)
        files[package.NAME] = files.pop(self.binary)
        self.assertEqual(self.run_debian_sequence(files), ["rejected", "removed", "removed"])

    def test_debian_sequence_rejects_a_leftover_after_removal(self):
        files = dict(self.files)
        files[package.NAME] = files.pop(self.binary)
        with self.assertRaisesRegex(ValueError, "Unexpected package contents"):
            self.run_debian_sequence(files, leftover="data")

    def run_debian_sequence(self, files, leftover=None):
        """Run the real check_debian and smoke steps with synthetic dpkg and window processes."""
        payloads = {}
        events = []

        def build(work, payload, version):
            archive = work / f"{version}.deb"
            payloads[archive] = payload
            return archive

        def run(command, **options):
            if command[0] == "dpkg-deb":
                write_payload(command[3] / package.PREFIX, payloads[command[2]])
                return subprocess.CompletedProcess(command, 0)
            if any(part.startswith("invalid-") for part in Path(options["cwd"]).parts):
                return subprocess.CompletedProcess(
                    command, 1, b"", package.RUST_PROFILE_REJECTED + b"\n")
            return verified_window(command)

        class Manager:
            def __init__(self, work):
                self.installed = work / "private" / package.PREFIX

            def verify_version(self, version):
                pass

            def install(self, archive, version):
                write_payload(self.installed, payloads[archive])

            def reject_invalid_upgrade(self):
                events.append("rejected")

            def remove(self):
                for name in files:
                    (self.installed / name).unlink()
                if leftover != "data":
                    (self.installed / "data").rmdir()
                events.append("removed")

        with (patch.object(package, "build_deb", build),
              patch.object(package, "PrivateDpkg", Manager),
              patch.object(package.subprocess, "run", run),
              contextlib.redirect_stdout(io.StringIO())):
            package.check_debian(self.root.resolve(), files, baseline=None)
        return events

    def test_msi_sequence_keeps_an_unmanaged_file_through_failed_and_valid_updates(self):
        installer = load_windows_installer()
        payloads = {}
        events = []

        def compile_msi(work, _wix, version, *, fail_upgrade=False):
            archive = work / ("aborted.msi" if fail_upgrade else f"preview-{version}.msi")
            payloads[archive] = {name: package.PackageFile.capture(work / "payload" / name)
                                 for name in self.files}
            return archive

        def run_msi(work, archive, action):
            events.append((action, archive.name))
            installed = work / "MSI installation"
            log = b"installed"
            if action == "remove":
                for name in self.files:
                    (installed / name).unlink()
            elif action == "admin":
                write_payload(work / "Administrative image/App", payloads[archive])
            elif archive.name == "aborted.msi":
                log = b"OBDIUM_TEST_UPGRADE_ABORT"
            else:
                write_payload(installed, payloads[archive])
            (work / f"{action}.log").write_bytes(log)
            if log != b"installed":
                raise subprocess.CalledProcessError(1, "powershell.exe")

        work = self.root.resolve() / "msi"
        work.mkdir()
        profile = package.UpgradeProfile.create(work)
        with (patch.object(installer, "compile_msi", compile_msi),
              patch.object(installer, "run_msi", run_msi),
              patch.object(package.subprocess, "run", verified_window),
              patch.dict(os.environ, {"WIX": str(self.root)}),
              contextlib.redirect_stdout(io.StringIO())):
            installer.check_msi(work, self.files, profile, baseline=None)
        self.assertEqual((work / "MSI installation/preserve.txt").read_bytes(), b"unmanaged")
        self.assertEqual(events, [
            ("install", "preview-0.1.0.msi"), ("remove", "preview-0.1.0.msi"),
            ("install", "preview-0.0.9.msi"), ("install", "aborted.msi"),
            ("install", "preview-0.1.0.msi"), ("remove", "preview-0.1.0.msi"),
            ("admin", "preview-0.1.0.msi"),
        ])

    def test_unmanaged_files_are_exact_and_cannot_replace_the_payload(self):
        installed = package.portable(self.root, self.files)
        marker = installed / "preserve.txt"
        marker.write_bytes(b"unmanaged")
        unmanaged = {marker.name: package.PackageFile.capture(marker)}
        package.verify(installed, self.files, unmanaged)
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            package.verify(installed, self.files)
        for name in ("LICENSE", "data", "data/extra.txt", "../escape", "..", ""):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "unmanaged"):
                package.verify(installed, self.files, {name: unmanaged[marker.name]})
        marker.write_bytes(b"different")
        with self.assertRaisesRegex(ValueError, "mismatch"):
            package.verify(installed, self.files, unmanaged)
        marker.unlink()
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            package.verify(installed, self.files, unmanaged)

    def test_only_the_deliberately_invalid_archive_error_is_expected(self):
        diagnostic = "dpkg-deb: error: 'invalid.deb' is not a Debian format archive\n"
        package.verify_rejection(1, diagnostic)
        for status, error in [
            (0, diagnostic), (2, diagnostic), (1, "lock unavailable"),
            (1, diagnostic.replace("invalid.deb", "other.deb")),
        ]:
            with self.subTest(status=status), self.assertRaisesRegex(ValueError, "rejection"):
                package.verify_rejection(status, error)
