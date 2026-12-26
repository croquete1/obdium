"""Check bounded APT retries and literal selection without installing packages."""
import os
import shlex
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
        self.script = SCRIPT
        self.env = {k: v for k, v in os.environ.items() if k not in SETTINGS}
        self.env.update(PATH=str(self.root) + os.pathsep + os.environ["PATH"],
                        CALL_LOG=str(self.log), APT_RETRY_DELAY="0",
                        RUNNER_ENVIRONMENT="self-hosted")
        # Never execute the supplied sudo/apt/dpkg arguments.
        self.fake("timeout", """#!/bin/bash
[[ "$DEBIAN_FRONTEND" == noninteractive ]] || exit 97
printf '%s\\n' "$*" >> "$CALL_LOG"
for option in "$@"; do
  if [[ "$option" == Dir::Etc::sourceparts=* ]]; then
    parts="${option#*=}"
    target="$CALL_LOG.$(wc -l < "$CALL_LOG")"
    mkdir "$target" || exit 95
    cp -L "$parts"/* "$target" || exit 96
  fi
done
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
        environment = {**self.env, **overrides}
        bash = environment.get("OBDIUM_TEST_BASH") or "bash"
        # MSYS prepends its tools; keep test doubles ahead of them.
        if os.name == "nt" and bash != "bash":
            command = [
                bash,
                "-c",
                (
                    'root="$(cygpath -u "$1")"; '
                    'script="$(cygpath -u "$2")"; '
                    'CALL_LOG="$(cygpath -u "$CALL_LOG")"; export CALL_LOG; '
                    'if [[ -n "$TERM_MARKER" ]]; then '
                    'TERM_MARKER="$(cygpath -u "$TERM_MARKER")"; export TERM_MARKER; fi; '
                    'PATH="$root:$PATH"; export PATH; '
                    'shift 2; exec bash "$script" "$@"'
                ),
                "apt-test",
                str(self.root),
                str(self.script),
                *packages,
            ]
        else:
            command = ["bash", str(self.script), *packages]
        return subprocess.run(
            command, env=environment, capture_output=True, text=True, timeout=5,
        )

    def calls(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def hosted_sources(self):
        # Only relocate the root in this test copy. Production has no override.
        root = self.root / "apt"
        parts = root / "sources.list.d"
        parts.mkdir(parents=True)
        self.script = self.root / "fixture.sh"
        source = SCRIPT.read_text(encoding="utf-8")
        self.assertEqual(source.count("local apt_root=/etc/apt"), 1)
        self.script.write_text(source.replace(
            "local apt_root=/etc/apt", f"local apt_root={shlex.quote(str(root))}"),
            encoding="utf-8")
        self.env.update(GITHUB_ACTIONS="true", RUNNER_ENVIRONMENT="github-hosted",
                        RUNNER_OS="Linux")
        self.mirrors = root / "apt-mirrors.txt"
        self.mirrors.write_text(
            "http://azure.archive.ubuntu.com/ubuntu/\tpriority:1\n"
            "https://archive.ubuntu.com/ubuntu/\tpriority:2\n"
            "https://security.ubuntu.com/ubuntu/\tpriority:3\n", encoding="utf-8")
        self.ubuntu = parts / "ubuntu.sources"
        self.original = "\n".join(
            f"Types: deb\nURIs: mirror+file:/etc/apt/apt-mirrors.txt\nSuites: {suites}\n"
            "Components: main universe restricted multiverse\n"
            "Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg\n"
            for suites in ("noble noble-updates noble-backports", "noble-security"))
        self.ubuntu.write_text(self.original, encoding="utf-8")
        for name in ("extra.list", "other.sources"):
            (parts / name).write_text(f"# {name}\n", encoding="utf-8")

    def assert_archive(self, number, host):
        call = self.calls()[number - 1]
        self.assertIn("-o APT::Get::List-Cleanup=false", call)
        source = next(arg for arg in shlex.split(call) if arg.startswith("Dir::Etc::sourceparts="))
        self.assertFalse(Path(source.split("=", 1)[1]).exists())
        parts = self.root / f"calls.{number}"
        self.assertEqual((parts / "ubuntu.sources").read_text(), self.original.replace(
            "mirror+file:/etc/apt/apt-mirrors.txt", f"https://{host}.ubuntu.com/ubuntu/"))
        for name in ("extra.list", "other.sources"):
            self.assertEqual((parts / name).read_text(), f"# {name}\n")
        self.assertEqual(self.ubuntu.read_text(), self.original)

    def test_real_timeout_switches_only_after_the_slow_process_stops(self):
        self.hosted_sources()
        (self.root / "timeout").unlink()
        marker = self.root / "terminated"
        self.fake("apt-get", """#!/bin/bash
printf '%s\\n' "$*" >> "$CALL_LOG"
for arg in "$@"; do
  if [[ "$arg" == Dir::Etc::sourceparts=* ]]; then
    [[ -f "$TERM_MARKER" ]] || exit 94
    grep -Fxq 'URIs: https://archive.ubuntu.com/ubuntu/' \\
      "${arg#*=}/ubuntu.sources" || exit 93
    exit 0
  fi
done
trap 'printf "term\\n" > "$TERM_MARKER"; exit 0' TERM
while :; do sleep 0.1; done
""")
        result = self.invoke(APT_UPDATE_TIMEOUT="1", APT_ATTEMPTS="2",
                             TERM_MARKER=str(marker))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("timed out after 1 s", result.stdout)
        self.assertEqual(marker.read_text(), "term\n")
        self.assertEqual(len(self.calls()), 3)
        self.assertTrue(self.calls()[1].endswith("Error-Mode=any update"))
        self.assertTrue(self.calls()[2].endswith("Pattern-Only=true install -y libudev-dev"))

    def test_slow_hosted_mirror_switches_update_and_install_together(self):
        self.hosted_sources()
        before = self.mirrors.read_bytes()
        result = self.invoke(FAKE_MODE="retry")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(len(self.calls()), 3)
        self.assertNotIn("sourceparts", self.calls()[0])
        self.assert_archive(2, "archive")
        self.assert_archive(3, "archive")
        self.assertIn("APT::Update::Error-Mode=any update", self.calls()[1])
        self.assertIn("APT::Cmd::Pattern-Only=true install -y libudev-dev", self.calls()[2])
        self.assertEqual(self.mirrors.read_bytes(), before)

    def test_real_apt_recognises_only_the_expected_ubuntu_retry_targets(self):
        self.hosted_sources()
        result = self.invoke(FAKE_MODE="fail")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(len(self.calls()), 3)
        # Reopen the captured source snapshots with APT in URI-only mode.
        # No privileged commands, cache writes to the host or network access.
        config = self.root / "isolated.conf"
        parts = self.root / "empty"
        parts.mkdir()
        lists = self.root / "lists"
        lists.mkdir()
        config.write_text(
            f'Dir::Etc::parts "{parts}";\nDir::Etc::main "/dev/null";\n'
            f'Dir::Etc::sourcelist "/dev/null";\nDir::State::lists "{lists}";\n'
            'Dir::Cache::pkgcache "";\nDir::Cache::srcpkgcache "";\n', encoding="utf-8")
        for number, host in ((2, "archive"), (3, "security")):
            self.assert_archive(number, host)
            command = shlex.split(self.calls()[number - 1])
            args = [f"Dir::Etc::sourceparts={self.root}/calls.{number}"
                    if arg.startswith("Dir::Etc::sourceparts=") else arg
                    for arg in command[command.index("apt-get") + 1:]]
            result = subprocess.run(
                ["apt-get", "--print-uris", *args], timeout=10,
                env={**os.environ, "APT_CONFIG": str(config), "LC_ALL": "C"},
                text=True, capture_output=True)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            root = f"https://{host}.ubuntu.com/ubuntu/dists/"
            urls = {shlex.split(line)[0] for line in result.stdout.splitlines()
                    if line.startswith("'")}
            self.assertTrue(all(url.startswith(root) for url in urls), urls)
            for suite in ("noble", "noble-updates", "noble-backports", "noble-security"):
                self.assertIn(f"{root}{suite}/InRelease", urls)

    def test_hosted_mirror_exhaustion_preserves_repair_and_failure(self):
        self.hosted_sources()
        result = self.invoke(FAKE_MODE="install_fail", FAKE_INSTALL_STATUS="137")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("final attempt (3/3)", result.stderr)
        self.assertEqual(len(self.calls()), 8)
        for index in (2, 5):
            self.assertTrue(self.calls()[index].endswith("dpkg --configure -a"))
        for number in (4, 5):
            self.assert_archive(number, "archive")
        for number in (7, 8):
            self.assert_archive(number, "security")

    def test_unknown_sources_and_ordinary_failures_keep_original_configuration(self):
        self.hosted_sources()
        for overrides in ({"RUNNER_ENVIRONMENT": "self-hosted"}, {"GITHUB_ACTIONS": ""},
                          {"RUNNER_OS": "Windows"}, {"FAKE_MODE": "partial_update_retry"},
                          {"FAKE_MODE": "install_retry", "FAKE_INSTALL_STATUS": "100"}):
            with self.subTest(overrides=overrides):
                result = self.invoke(**{"FAKE_MODE": "retry", **overrides})
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertNotIn("sourceparts", " ".join(self.calls()))
        for path, old, new in ((self.mirrors, "priority:2", "priority:2 suite:noble"),
                               (self.mirrors, "https://archive.ubuntu.com/", "https://example.invalid/"),
                               (self.ubuntu, "Signed-By:", "# Signed-By:"),
                               (self.ubuntu, "noble-security", "another-security"),
                               (self.ubuntu, "URIs: mirror+", "URIs: https://example.invalid/ mirror+")):
            with self.subTest(replacement=new):
                original = path.read_text()
                self.assertIn(old, original)
                path.write_text(original.replace(old, new, 1), encoding="utf-8")
                result = self.invoke(FAKE_MODE="retry")
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertNotIn("sourceparts", " ".join(self.calls()))
                path.write_text(original, encoding="utf-8")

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

    def test_literal_selection_is_required_on_every_install_attempt(self):
        result = self.invoke(FAKE_MODE="install_retry", APT_ATTEMPTS="2")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 5)
        for index in (1, 4):
            self.assertIn("-o APT::Cmd::Pattern-Only=true install -y ", calls[index])
        for index in (0, 2, 3):
            self.assertNotIn("APT::Cmd::Pattern-Only", calls[index])

    def test_real_apt_simulation_rejects_regex_fallback_and_accepts_literal_names(self):
        # The installed catalogue is synthetic, and there are no sources,
        # network downloads, real package changes or privileged commands.
        catalogue = self.root / "catalogue"
        catalogue.mkdir()
        for directory in ("parts", "sources", "lists", "archives"):
            (catalogue / directory).mkdir()
        for name in ("apt-main.conf", "sources.list", "extended_states"):
            (catalogue / name).touch()
        (catalogue / "status").write_text("".join(
            f"Package: {name}\nStatus: install ok installed\nPriority: optional\n"
            "Section: misc\nInstalled-Size: 1\n"
            "Maintainer: Fixture <fixture@example.invalid>\nArchitecture: all\n"
            "Version: 1.0\nDescription: synthetic fixture\n\n"
            for name in ("obdium-fixture-x", "obdium.real+1", "obdium-plain")
        ), encoding="utf-8")
        config = catalogue / "apt.conf"
        settings = {
            "Dir::Etc::main": catalogue / "apt-main.conf",
            "Dir::Etc::parts": catalogue / "parts",
            "Dir::Etc::sourcelist": catalogue / "sources.list",
            "Dir::Etc::sourceparts": catalogue / "sources",
            "Dir::State::status": catalogue / "status",
            "Dir::State::extended_states": catalogue / "extended_states",
            "Dir::State::lists": catalogue / "lists",
            "Dir::Cache::archives": catalogue / "archives",
            "Dir::Cache::pkgcache": "",
            "Dir::Cache::srcpkgcache": "",
        }
        config.write_text("".join(f'{key} "{value}";\n'
                                  for key, value in settings.items()), encoding="utf-8")
        # Forward the actual apt-get arguments captured from the helper,
        # bypassing the fake binaries only for this read-only simulation.
        real_env = {**os.environ, "APT_CONFIG": str(config), "LC_ALL": "C"}
        for package, exists in (("obdium.fixture.x", False),
                                ("obdium.real+1", True),
                                ("obdium-plain", True),
                                ("obdium-absent", False)):
            with self.subTest(package=package):
                result = self.invoke(packages=(package,))
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                command = shlex.split(self.calls()[1])
                args = command[command.index("apt-get") + 1:]
                result = subprocess.run(["apt-get", "-s", "--no-download", *args],
                                        env=real_env, capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode == 0, exists,
                                 result.stdout + result.stderr)
                if exists:
                    self.assertIn(package, result.stdout)
                else:
                    self.assertIn(package, result.stderr)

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
        self.assertEqual(len(calls), 2)
        for index in (0, 1):
            self.assertTrue(calls[index].endswith("-o APT::Update::Error-Mode=any update"))
        self.assertFalse(any("dpkg --configure -a" in call for call in calls))
        self.assertFalse(any("install -y" in call for call in calls))
        self.assertIn("apt-get update", result.stderr)

    def test_partial_index_failure_can_recover_with_clean_update(self):
        result = self.invoke(FAKE_MODE="partial_update_retry", APT_ATTEMPTS="2")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[0].endswith("-o APT::Update::Error-Mode=any update"))
        self.assertTrue(calls[1].endswith("-o APT::Update::Error-Mode=any update"))
        self.assertTrue(calls[2].endswith("install -y libudev-dev"))
        self.assertFalse(any("dpkg --configure -a" in call for call in calls))
        self.assertNotIn("APT::Update::Error-Mode", calls[2])

    def test_update_timeout_retries_without_repair(self):
        result = self.invoke(FAKE_MODE="retry", APT_ATTEMPTS="2", APT_DPKG_TIMEOUT="60")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 3)
        for index in (0, 1):
            self.assertTrue(calls[index].endswith("update"))
            self.assertIn("APT::Update::Error-Mode=any", calls[index])
        self.assertFalse(any("dpkg --configure -a" in call for call in calls))
        self.assertTrue(calls[2].endswith("install -y libudev-dev"))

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

    def test_wait_precedes_repair_even_when_the_lock_persists(self):
        self.fake("sleep", '#!/bin/bash\necho "wait $1" >> "$CALL_LOG"\n')
        for repair_status in ("0", "2"):
            with self.subTest(repair=repair_status):
                result = self.invoke(FAKE_MODE="install_retry", FAKE_INSTALL_STATUS="124",
                                     FAKE_REPAIR_STATUS=repair_status, APT_ATTEMPTS="2",
                                     APT_RETRY_DELAY="15")
                calls = self.calls()
                self.assertEqual(calls.count("wait 15"), 1)
                self.assertTrue(calls[1].endswith("install -y libudev-dev"))
                self.assertEqual(calls[2], "wait 15")
                self.assertTrue(calls[3].endswith("dpkg --configure -a"))
                if repair_status == "2":
                    self.assertEqual(result.returncode, 1)
                    self.assertEqual(len(calls), 4)
                    self.assertIn("no further attempt", result.stderr)
                else:
                    self.assertEqual(result.returncode, 0)
                    self.assertEqual(len(calls), 6)
                    self.assertTrue(calls[4].endswith(" update"))
                    self.assertTrue(calls[5].endswith("install -y libudev-dev"))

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

    def test_update_failure_skips_dpkg_repair_and_keeps_retrying(self):
        result = self.invoke(FAKE_MODE="fail", FAKE_REPAIR_STATUS="124",
                             APT_ATTEMPTS="2")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("apt-get update", result.stderr)
        self.assertIn("final attempt", result.stderr)
        self.assertNotIn("no further attempt", result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 2, result.stdout + result.stderr)
        self.assertTrue(all(call.endswith(
            "-o APT::Update::Error-Mode=any update") for call in calls))
        self.assertFalse(any("dpkg --configure -a" in call for call in calls))

    def test_single_update_failure_is_final_without_install(self):
        result = self.invoke(FAKE_MODE="fail", APT_ATTEMPTS="1")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("final attempt", result.stderr)
        calls = self.calls()
        self.assertEqual(len(calls), 1, result.stdout + result.stderr)
        self.assertTrue(calls[0].endswith(
            "-o APT::Update::Error-Mode=any update"))
        self.assertFalse(any("install -y" in call for call in calls))
        self.assertFalse(any("dpkg --configure -a" in call for call in calls))


if __name__ == "__main__":
    unittest.main()
