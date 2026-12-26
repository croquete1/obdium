#!/usr/bin/env bash
# Install Ubuntu packages on CI runners with bounded time and attempts.
#
# Why: hosted runners pick an archive mirror from /etc/apt/apt-mirrors.txt.
# On 2026-12-08 the selected EC2 mirror served ~30 kB/s; apt kept receiving
# bytes, so its own timeouts never fired, and the step ran until the job was
# cancelled (35+ min, three times). Every attempt here has a hard limit, and a
# failure ends with an explicit error instead of an unbounded wait.
#
# Usage: apt-install.sh <package>...
# Tunables (seconds / count): APT_UPDATE_TIMEOUT (120), APT_INSTALL_TIMEOUT
# (420), APT_DPKG_TIMEOUT (120), APT_ATTEMPTS (3), APT_RETRY_DELAY (15).
# Phase limits: 1–900 s; attempts: 1–5; retry delay: 0–60 s.
set -euo pipefail

if [ "$#" -eq 0 ]; then
  echo "::error title=apt-install::No packages given" >&2
  exit 2
fi

# This helper installs named prerequisites, not arbitrary apt expressions.
# Reject options, local files, version/architecture selectors, patterns and
# apt's trailing + / - operation modifiers before any privileged command.
for package in "$@"; do
  if [[ ! "$package" =~ ^[a-z0-9][a-z0-9.+-]*[a-z0-9.]$ ]]; then
    echo "::error title=apt-install::Invalid package name; expected a literal Debian package name without operation modifiers" >&2
    exit 2
  fi
done

update_timeout="${APT_UPDATE_TIMEOUT-120}"
install_timeout="${APT_INSTALL_TIMEOUT-420}"
attempts="${APT_ATTEMPTS-3}"
retry_delay="${APT_RETRY_DELAY-15}"
dpkg_timeout="${APT_DPKG_TIMEOUT-120}"

# timeout 0 disables the deadline. Reject it, empty overrides, leading
# zeroes and oversized values before arithmetic or any package operation.
validate_setting() {
  local name="$1" value="$2" minimum="$3" maximum="$4"
  if [[ ! "$value" =~ ^(0|[1-9][0-9]{0,2})$ ]] ||
    (( value < minimum || value > maximum )); then
    echo "::error title=apt-install::$name must be a decimal integer between $minimum and $maximum" >&2
    exit 2
  fi
}

validate_setting APT_UPDATE_TIMEOUT "$update_timeout" 1 900
validate_setting APT_INSTALL_TIMEOUT "$install_timeout" 1 900
validate_setting APT_DPKG_TIMEOUT "$dpkg_timeout" 1 900
validate_setting APT_ATTEMPTS "$attempts" 1 5
validate_setting APT_RETRY_DELAY "$retry_delay" 0 60

apt_options=(
  -o Acquire::Retries=3
  -o Acquire::http::Timeout=30
  -o Acquire::https::Timeout=30
  -o DPkg::Lock::Timeout=120
)

# On GitHub-hosted Noble a steady trickle can outlast the deadline
# without the mirror transport ever trying its next configured priority.
# Use a private source list for just the next update/install pair.
retry_dir=''
retry_options=()

clear_retry_sources() {
  local entry
  retry_options=()
  if [[ -n "$retry_dir" && -d "$retry_dir" && ! -L "$retry_dir" ]]; then
    for entry in "$retry_dir"/*.{list,sources}; do
      if [[ -L "$entry" || "$entry" == "$retry_dir/ubuntu.sources" ]]; then
        unlink -- "$entry"
      fi
    done
    rmdir -- "$retry_dir"
    retry_dir=''
  fi
}
trap clear_retry_sources EXIT

select_retry_archive() {
  local apt_root=/etc/apt
  local priority="$1" uri entry
  local parts="$apt_root/sources.list.d" mirrors="$apt_root/apt-mirrors.txt"
  local ubuntu="$parts/ubuntu.sources"
  case "$priority" in
    2) uri=https://archive.ubuntu.com/ubuntu/ ;;
    3) uri=https://security.ubuntu.com/ubuntu/ ;;
    *) return 0 ;;
  esac
  if [[ ${GITHUB_ACTIONS-} != true || ${RUNNER_ENVIRONMENT-} != github-hosted ||
        ${RUNNER_OS-} != Linux || ! -d "$parts" || -L "$parts" ||
        ! -r "$parts" || ! -x "$parts" ||
        ! -f "$ubuntu" || -L "$ubuntu" || ! -r "$ubuntu" ||
        ! -f "$mirrors" || -L "$mirrors" || ! -r "$mirrors" ]] ||
    ! grep -Fxq "$uri"$'\tpriority:'"$priority" "$mirrors"; then
    return 0
  fi
  # Only recognise the runner's signed Ubuntu entries. Keep the original
  # configuration for other suites, keyrings or scoped mirror entries.
  if ! awk '
    function finish() {
      if (fields && (types != 1 || urls != 1 || keys != 1 || suites != 1)) bad = 1
      fields = types = urls = keys = suites = 0
    }
    /^#/ { next }
    /^[[:space:]]*$/ { finish(); next }
    { fields++ }
    /^Types: deb$/ { types++; next }
    /^URIs: mirror\+file:\/etc\/apt\/apt-mirrors\.txt$/ { urls++; next }
    /^Signed-By: \/usr\/share\/keyrings\/ubuntu-archive-keyring\.gpg$/ { keys++; next }
    /^Suites: noble noble-updates noble-backports$/ { suites++; main++; next }
    /^Suites: noble-security$/ { suites++; security++; next }
    /^Components: / { next }
    { bad = 1 }
    END { finish(); exit (bad || main != 1 || security != 1) }
  ' "$ubuntu"; then
    return 0
  fi
  retry_dir="$(mktemp -d -- /tmp/obdium-apt.XXXXXXXXXX)"
  for entry in "$parts"/*.{list,sources}; do
    if [[ "$entry" != "$ubuntu" && ( -e "$entry" || -L "$entry" ) ]]; then
      ln -s -- "$entry" "$retry_dir/"
    fi
  done
  sed "s|^URIs: mirror+file:/etc/apt/apt-mirrors\\.txt$|URIs: $uri|" \
    "$ubuntu" > "$retry_dir/ubuntu.sources"
  # Preserve the runner's ordinary mirror indexes during this transient update.
  retry_options=(-o "Dir::Etc::sourceparts=$retry_dir" -o APT::Get::List-Cleanup=false)
  echo "apt-install: retry with configured Ubuntu archive priority $priority ($uri)"
}

describe() {
  case "$1" in
    124) echo "timed out after $2 s" ;;
    137) echo "killed after exceeding $2 s" ;;
    *) echo "failed with exit code $1" ;;
  esac
}

# Run the monitor with the same privileges as apt/dpkg so timeout can
# signal the monitored process group directly. Never prompt for a password.
run_phase() {
  local limit="$1"
  shift
  local status=0
  sudo -n env DEBIAN_FRONTEND=noninteractive timeout --kill-after=30 "$limit" \
    apt-get "${apt_options[@]}" "${retry_options[@]}" "$@" || status=$?
  return "$status"
}

attempt=1
while :; do
  echo "::group::apt attempt $attempt/$attempts: ${*}"
  phase=update limit="$update_timeout" status=0
  # APT can otherwise succeed with stale indexes after a partial mirror failure.
  run_phase "$update_timeout" -o APT::Update::Error-Mode=any update || status=$?
  if [ "$status" -eq 0 ]; then
    phase=install limit="$install_timeout"
    # APT can fall back to a regex when a literal name containing '.' or '+'
    # is absent. Pattern-Only permits only explicitly anchored regexes,
    # which the package-name validation above already rejects.
    run_phase "$install_timeout" -o APT::Cmd::Pattern-Only=true install -y "$@" || status=$?
  fi
  echo "::endgroup::"

  if [ "$status" -eq 0 ]; then
    echo "apt-install: installed ${#} package(s) on attempt $attempt/$attempts"
    exit 0
  fi

  reason="$(describe "$status" "$limit")"
  if [ "$attempt" -ge "$attempts" ]; then
    if [ "$status" -eq 124 ] || [ "$status" -eq 137 ]; then
      hint="The runner's package mirror is unavailable or too slow: an infrastructure failure, not a project result. Re-run the job; do not treat it as passed."
    else
      hint="apt reported an error: check the package names and the log above before re-running."
    fi
    echo "::error title=apt-install::apt-get $phase $reason on the final attempt ($attempt/$attempts). $hint" >&2
    exit 1
  fi
  echo "::warning title=apt-install::apt-get $phase $reason (attempt $attempt/$attempts); retrying in ${retry_delay} s"
  # A timed-out apt process may leave dpkg finishing an unpack. Give it
  # the existing retry interval to release its lock before attempting repair.
  sleep "$retry_delay"
  if [ "$phase" = install ]; then
    # An interrupted unpack must be completed before retrying; downloaded
    # archives are kept so the next attempt resumes instead of starting over.
    # The repair is bounded too: if it cannot finish, retrying would only meet
    # a locked or broken dpkg state, so stop with an explicit error.
    repair_status=0
    sudo -n env DEBIAN_FRONTEND=noninteractive timeout --kill-after=30 "$dpkg_timeout" \
      dpkg --configure -a || repair_status=$?
    if [ "$repair_status" -ne 0 ]; then
      echo "::error title=apt-install::dpkg --configure -a $(describe "$repair_status" "$dpkg_timeout") after attempt $attempt/$attempts; the package database could not be repaired, so no further attempt is made. Infrastructure failure, not a project result; do not treat it as passed." >&2
      exit 1
    fi
  fi
  clear_retry_sources
  attempt=$((attempt + 1))
  if [[ "$status" -eq 124 || "$status" -eq 137 ]]; then
    select_retry_archive "$attempt"
  fi
done
