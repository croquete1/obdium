"""Check bounded APT retry behavior without invoking actual package tools."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().parents[2] / "scripts/ci/apt-install.sh"
SETTINGS = ("APT_UPDATE_TIMEOUT", "APT_INSTALL_TIMEOUT", "APT_DPKG_TIMEOUT",
            "APT_ATTEMPTS", "APT_RETRY_DELAY")


class AptTimeoutContractTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.log = self.root / "calls"
        self.env = {k: v for k, v in os.environ.items() if k not in SETTINGS}
        self.env.update(PATH=str(self.root) + os.pathsep + os.environ["PATH"],
                        CALL_LOG=str(self.log), APT_RETRY_DELAY="0")
        # Never execute the supplied sudo/apt/dpkg arguments.
        self.fake("timeout", """#!/bin/bash
[[ "$DEBIAN_FRONTEND" == noninteractive ]] || exit 97
printf '%s\\n' "$*" >> "$CALL_LOG"
case "$*" in
  *'dpkg --configure -a'*) exit "$FAKE_REPAIR_STATUS" ;;
  *'apt-get '*update)
    if [[ "$FAKE_MODE" == retry && ! -f "$CALL_LOG.once" ]]; then
      touch "$CALL_LOG.once"
      exit 124
    fi
    if [[ "$FAKE_MODE" == fail ]]; then exit 124; fi
    if [[ "$FAKE_MODE" == partial_update || "$FAKE_MODE" == partial_update_retry ]]; then
      if [[ "$FAKE_MODE" == partial_update || ! -f "$CALL_LOG.partial-once" ]]; then
        touch "$CALL_LOG.partial-once"
        echo "simulated partial index failure" >&2
        # Model apt's default warning-only outcome versus strict error mode.
        if [[ "$*" == *" -o APT::Update::Error-Mode=any update" ]]; then exit 100; fi
      fi
    fi ;;
  *'apt-get '*"install -y "*)
    if [[ "$FAKE_MODE" == install_retry && ! -f "$CALL_LOG.install-once" ]]; then
      touch "$CALL_LOG.install-once"
      exit "$FAKE_INSTALL_STATUS"
    fi
    if [[ "$FAKE_MODE" == install_fail ]]; then exit "$FAKE_INSTALL_STATUS"; fi ;;
esac
exit 0
""")
        # Assert the monitor runs inside non-interactive sudo, not outside it.
        # This fake never elevates privileges.
        self.fake("sudo", """#!/bin/bash
[[ "$1" == -n && "$2" == env && "$3" == DEBIAN_FRONTEND=noninteractive &&
   "$4" == timeout ]] || exit 98
shift
exec "$@"
""")
        for name in ("apt-get", "dpkg"):
            self.fake(name, "#!/bin/bash\nexit 99\n")
        self.env.update(FAKE_MODE="success", FAKE_REPAIR_STATUS="0",
                        FAKE_INSTALL_STATUS="124")

    def fake(self, name, content):
        path = self.root / name
        path.write_text(content, encoding="utf-8")
        path.chmod(0o755)

    def invoke(self, packages=("libudev-dev",), **overrides):
        self.log.unlink(missing_ok=True)
        for suffix in (".once", ".install-once", ".partial-once"):
            self.log.with_name(self.log.name + suffix).unlink(missing_ok=True)
        return subprocess.run(
            ["bash", str(SCRIPT), *packages],
            env={**self.env, **overrides}, capture_output=True, text=True, timeout=5,
        )

    def calls(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def test_no_packages_fail_before_package_operations(self):
        result = self.invoke(packages=())
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("No packages given", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_nonliteral_package_arguments_never_reach_sudo(self):
        for package in ("", "-o", "--allow-unauthenticated", "./local.deb",
                        "/tmp/local.deb", "libudev-dev-", "libudev-dev+",
                        "libudev-dev=1", "libudev-dev:amd64", "lib*", "?installed",
                        "lib[abc]", "libudev dev", "Libudev-dev", "x", "lib\nudev"):
            with self.subTest(package=package):
                result = self.invoke(packages=("libudev-dev", package))
                self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                self.assertIn("Invalid package name", result.stderr)
                self.assertEqual(self.calls(), [])

    def test_literal_package_names_with_punctuation_are_accepted(self):
        packages = ("libwebkit2gtk-4.1-dev", "libgtk-3-dev", "libx11-xcb-dev",
                    "pkg-config", "g++-12", "file", "rpm")
        result = self.invoke(packages=packages)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(len(self.calls()), 2)
        self.assertTrue(self.calls()[1].endswith("install -y " + " ".join(packages)))

    def test_invalid_settings_fail_before_package_operations(self):
        for name in SETTINGS:
            for value in ("", "-1", "01", "999999999999999999999", "abc"):
                with self.subTest(name=name, value=value):
                    result = self.invoke(**{name: value})
                    self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
                    self.assertIn(name, result.stderr)
                    self.assertEqual(self.calls(), [])

    def test_zero_disallowed_except_retry_delay(self):
        for name in SETTINGS[:-1]:
            with self.subTest(name=name):
                self.assertEqual(self.invoke(**{name: "0"}).returncode, 2)
                self.assertEqual(self.calls(), [])
        self.assertEqual(self.invoke(APT_RETRY_DELAY="0").returncode, 0)
        self.assertEqual(len(self.calls()), 2)

    def test_upper_bounds(self):
        for name, value in zip(SETTINGS, ("901", "901", "901", "6", "61")):
            with self.subTest(name=name):
                self.assertEqual(self.invoke(**{name: value}).returncode, 2)
                self.assertEqual(self.calls(), [])

    def test_defaults_and_valid_overrides(self):
        self.assertEqual(self.invoke().returncode, 0)
        self.assertTrue(self.calls()[0].startswith("--kill-after=30 120 "))
        self.assertTrue(self.calls()[1].startswith("--kill-after=30 420 "))
        self.assertEqual(self.invoke(APT_UPDATE_TIMEOUT="1", APT_INSTALL_TIMEOUT="900").returncode, 0)
        self.assertTrue(self.calls()[0].startswith("--kill-after=30 1 "))
        self.assertTrue(self.calls()[1].startswith("--kill-after=30 900 "))

    def test_partial_index_failure_never_installs_from_stale_metadata(self):
        result = self.invoke(FAKE_MODE="partial_update", APT_ATTEMPTS="2")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 3)
        for index in (0, 2):
            self.assertTrue(calls[index].endswith("-o APT::Update::Error-Mode=any update"))
        self.assertIn("dpkg --configure -a", calls[1])
        self.assertFalse(any("install -y" in call for call in calls))
        self.assertIn("apt-get update", result.stderr)

    def test_partial_index_failure_can_recover_with_clean_update(self):
        result = self.invoke(FAKE_MODE="partial_update_retry", APT_ATTEMPTS="2")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 4)
        self.assertTrue(calls[0].endswith("-o APT::Update::Error-Mode=any update"))
        self.assertIn("dpkg --configure -a", calls[1])
        self.assertTrue(calls[2].endswith("-o APT::Update::Error-Mode=any update"))
        self.assertTrue(calls[3].endswith("install -y libudev-dev"))
        self.assertNotIn("APT::Update::Error-Mode", calls[3])

    def test_retry_repairs_and_resumes(self):
        result = self.invoke(FAKE_MODE="retry", APT_ATTEMPTS="2", APT_DPKG_TIMEOUT="60")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 4)
        self.assertIn("--kill-after=30 60", calls[1])
        self.assertIn("dpkg --configure -a", calls[1])
        self.assertTrue(calls[3].endswith("install -y libudev-dev"))

    def test_install_timeout_or_kill_repairs_and_retries(self):
        for status in ("124", "137"):
            with self.subTest(status=status):
                result = self.invoke(FAKE_MODE="install_retry", FAKE_INSTALL_STATUS=status,
                                     APT_ATTEMPTS="2", APT_UPDATE_TIMEOUT="17",
                                     APT_INSTALL_TIMEOUT="29", APT_DPKG_TIMEOUT="11")
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                calls = self.calls()
                self.assertEqual(len(calls), 5)
                for index in (0, 3):
                    self.assertTrue(calls[index].startswith("--kill-after=30 17 "))
                    self.assertTrue(calls[index].endswith(" update"))
                for index in (1, 4):
                    self.assertTrue(calls[index].startswith("--kill-after=30 29 "))
                    self.assertTrue(calls[index].endswith("install -y libudev-dev"))
                self.assertTrue(calls[2].startswith("--kill-after=30 11 "))
                self.assertTrue(calls[2].endswith("dpkg --configure -a"))
                self.assertIn("apt-get install", result.stdout)

    def test_install_final_failure_is_not_success(self):
        for status in ("124", "137", "100"):
            with self.subTest(status=status):
                result = self.invoke(FAKE_MODE="install_fail", FAKE_INSTALL_STATUS=status,
                                     APT_ATTEMPTS="2", APT_INSTALL_TIMEOUT="29")
                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn("apt-get install", result.stderr)
                self.assertIn("final attempt", result.stderr)
                calls = self.calls()
                self.assertEqual(len(calls), 5)
                self.assertTrue(calls[-1].startswith("--kill-after=30 29 "))
                self.assertTrue(calls[-1].endswith("install -y libudev-dev"))

    def test_install_failure_with_failed_repair_stops_retry(self):
        result = self.invoke(FAKE_MODE="install_fail", FAKE_REPAIR_STATUS="124")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("no further attempt", result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[1].endswith("install -y libudev-dev"))
        self.assertTrue(calls[2].endswith("dpkg --configure -a"))

    def test_real_timeout_signals_simulated_apt_process(self):
        # Use the runner's GNU timeout, fake sudo without elevation, and a
        # cooperative child that records SIGTERM. No package tool is invoked.
        (self.root / "timeout").unlink()
        marker = self.root / "terminated"
        self.fake("apt-get", """#!/bin/bash
trap 'printf "term\\n" > "$TERM_MARKER"; exit 0' TERM
while :; do sleep 0.1; done
""")
        result = self.invoke(APT_UPDATE_TIMEOUT="1", APT_ATTEMPTS="1",
                             TERM_MARKER=str(marker))
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("timed out after 1 s", result.stderr)
        self.assertEqual(marker.read_text(), "term\n")

    def test_unavailable_noninteractive_sudo_fails_without_apt(self):
        self.fake("sudo", "#!/bin/bash\nexit 1\n")
        result = self.invoke(APT_ATTEMPTS="1")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("final attempt", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_final_failure_is_not_success(self):
        result = self.invoke(FAKE_MODE="fail", APT_ATTEMPTS="2")
        self.assertEqual(result.returncode, 1)
        self.assertIn("final attempt", result.stderr)
        self.assertEqual(len(self.calls()), 3)

    def test_failed_repair_stops_retry(self):
        result = self.invoke(FAKE_MODE="fail", FAKE_REPAIR_STATUS="124")
        self.assertEqual(result.returncode, 1)
        self.assertIn("no further attempt", result.stderr)
        self.assertEqual(len(self.calls()), 2)


if __name__ == "__main__":
    unittest.main()
