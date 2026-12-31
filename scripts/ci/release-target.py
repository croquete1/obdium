"""Verify the protected release tag and source commit before publication."""
import json
import os
import re
import subprocess
import sys
import tomllib
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


API_ROOT = "https://api.github.com"
API_TIMEOUT_SECONDS = 15
MAX_RESPONSE_BYTES = 1024 * 1024
MAX_TAG_DEPTH = 8
MAX_RULESETS_PER_REQUEST = 100
MAX_RULESET_DETAILS = 10
RELEASE_TAG_PATTERN = "refs/tags/v*"
REQUIRED_TAG_RULE_TYPES = frozenset({"update", "deletion"})
REPOSITORY_PATTERN = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+")
SHA_PATTERN = re.compile(r"[0-9a-f]{40}")
MAX_MANIFEST_BYTES = 256 * 1024
CARGO_MANIFEST = "backend/Cargo.toml"
TAURI_CONFIG = "backend/tauri.conf.json"
VERSION_TAG_PATTERN = re.compile(
    r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
)


def api_get(repository, resource, token, allow_not_found=False, expected_type=dict):
    url = f"{API_ROOT}/repos/{repository}/{resource}"
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "obdium-release-preflight",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    request = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=API_TIMEOUT_SECONDS) as response:
            if response.status != 200:
                raise ValueError(f"GitHub API request failed with status {response.status}")
            raw = response.read(MAX_RESPONSE_BYTES + 1)
    except urllib.error.HTTPError as error:
        status = error.code
        error.close()
        if allow_not_found and status == 404:
            return None
        raise ValueError(f"GitHub API request failed with status {status}") from None
    except (OSError, TimeoutError):
        raise ValueError("GitHub API request failed") from None

    if len(raw) > MAX_RESPONSE_BYTES:
        raise ValueError("GitHub API response exceeded the size limit")
    try:
        data = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise ValueError("GitHub API returned invalid JSON") from None
    if not isinstance(data, expected_type):
        raise ValueError("GitHub API returned an invalid response")
    return data


def has_protective_release_ruleset(repository):
    # Public ruleset metadata is read anonymously; GITHUB_TOKEN has no Rulesets scope.
    rulesets = api_get(
        repository,
        f"rulesets?per_page={MAX_RULESETS_PER_REQUEST}&includes_parents=true&targets=tag",
        token=None,
        expected_type=list,
    )
    if len(rulesets) >= MAX_RULESETS_PER_REQUEST:
        raise ValueError("Too many tag rulesets to validate safely")

    candidates = [
        summary
        for summary in rulesets
        if isinstance(summary, dict)
        and summary.get("target") == "tag"
        and summary.get("enforcement") == "active"
        and isinstance(summary.get("id"), int)
        and not isinstance(summary.get("id"), bool)
    ]
    if len(candidates) > MAX_RULESET_DETAILS:
        raise ValueError("Too many active tag rulesets to validate safely")

    for summary in candidates:
        ruleset_id = summary["id"]
        ruleset = api_get(
            repository,
            f"rulesets/{ruleset_id}?includes_parents=true",
            token=None,
        )
        if (
            ruleset.get("id") != ruleset_id
            or ruleset.get("target") != "tag"
            or ruleset.get("enforcement") != "active"
        ):
            continue
        conditions = ruleset.get("conditions")
        ref_name = conditions.get("ref_name") if isinstance(conditions, dict) else None
        if not isinstance(ref_name, dict):
            continue
        includes = ref_name.get("include")
        excludes = ref_name.get("exclude")
        if not isinstance(includes, list) or not isinstance(excludes, list):
            continue
        if RELEASE_TAG_PATTERN not in includes or excludes:
            continue
        rules = ruleset.get("rules")
        if not isinstance(rules, list):
            continue
        rule_types = {
            rule.get("type")
            for rule in rules
            if isinstance(rule, dict) and isinstance(rule.get("type"), str)
        }
        if REQUIRED_TAG_RULE_TYPES.issubset(rule_types):
            return True
    return False


def local_tag_commit(workspace, tag):
    try:
        result = subprocess.run(
            ["git", "-C", str(workspace), "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"],
            check=True,
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        raise ValueError("Release tag is unavailable in the checked-out source") from None
    commit = result.stdout.strip()
    if not SHA_PATTERN.fullmatch(commit):
        raise ValueError("Release tag resolved to an invalid commit")
    return commit


def tagged_file(workspace, commit, path):
    try:
        result = subprocess.run(
            ["git", "-C", str(workspace), "show", f"{commit}:{path}"],
            check=True,
            capture_output=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        raise ValueError(f"{path} is unavailable in the release commit") from None
    if len(result.stdout) > MAX_MANIFEST_BYTES:
        raise ValueError(f"{path} exceeds the manifest size limit")
    try:
        return result.stdout.decode("utf-8")
    except UnicodeDecodeError:
        raise ValueError(f"{path} is not valid UTF-8") from None


def release_package_version(workspace, commit):
    """Read Cargo's package version and reject a Tauri override (BUG-013)."""
    try:
        cargo = tomllib.loads(tagged_file(workspace, commit, CARGO_MANIFEST))
    except tomllib.TOMLDecodeError:
        raise ValueError(f"{CARGO_MANIFEST} is not valid TOML") from None
    try:
        tauri = json.loads(tagged_file(workspace, commit, TAURI_CONFIG))
    except json.JSONDecodeError:
        raise ValueError(f"{TAURI_CONFIG} is not valid JSON") from None
    package = cargo.get("package")
    cargo_version = package.get("version") if isinstance(package, dict) else None
    if not isinstance(cargo_version, str):
        raise ValueError(f"{CARGO_MANIFEST} must declare a literal package version")
    if not isinstance(tauri, dict):
        raise ValueError(f"{TAURI_CONFIG} must be a JSON object")
    if "version" in tauri:
        raise ValueError(
            f"{TAURI_CONFIG} must omit version; {CARGO_MANIFEST} is the single source"
        )
    return cargo_version


def remote_tag_commit(repository, tag, token):
    encoded_tag = urllib.parse.quote(tag, safe="")
    reference = api_get(
        repository, f"git/ref/tags/{encoded_tag}", token
    )
    target = reference.get("object")
    seen = set()
    for _ in range(MAX_TAG_DEPTH):
        if not isinstance(target, dict):
            raise ValueError("GitHub returned an invalid tag object")
        target_sha = target.get("sha")
        target_type = target.get("type")
        if not isinstance(target_sha, str) or not SHA_PATTERN.fullmatch(target_sha):
            raise ValueError("GitHub returned an invalid tag object SHA")
        if target_type == "commit":
            return target_sha
        if target_type != "tag" or target_sha in seen:
            raise ValueError("GitHub tag chain is invalid")
        seen.add(target_sha)
        tag_object = api_get(repository, f"git/tags/{target_sha}", token)
        target = tag_object.get("object")
    raise ValueError("GitHub tag chain exceeded the depth limit")


def validate_release_target(
    *, tag, sha, repository, ref, ref_name, ref_type, ref_protected, workspace, token
):
    if not isinstance(token, str) or not token:
        raise ValueError("GitHub token is unavailable")
    if not isinstance(repository, str) or not REPOSITORY_PATTERN.fullmatch(repository):
        raise ValueError("Invalid repository identity")
    if not isinstance(tag, str) or not VERSION_TAG_PATTERN.fullmatch(tag):
        raise ValueError("Release tag must use a stable vMAJOR.MINOR.PATCH version")
    if not isinstance(sha, str) or not SHA_PATTERN.fullmatch(sha):
        raise ValueError("Invalid workflow source SHA")
    if ref_type != "tag" or ref != f"refs/tags/{tag}" or ref_name != tag:
        raise ValueError("Dispatch must target the exact release tag")
    if ref_protected != "true":
        raise ValueError("Release tag is not protected by a repository ruleset")
    if local_tag_commit(workspace, tag) != sha:
        raise ValueError("Checked-out tag does not match the workflow source SHA")
    cargo_version = release_package_version(workspace, sha)
    if cargo_version != tag[1:]:
        raise ValueError(
            f"Release tag {tag} does not match {CARGO_MANIFEST} ({cargo_version})"
        )
    if not has_protective_release_ruleset(repository):
        raise ValueError(
            "No active refs/tags/v* ruleset prevents release-tag updates and deletions"
        )
    if remote_tag_commit(repository, tag, token) != sha:
        raise ValueError("Remote release tag does not match the workflow source SHA")

    release = api_get(
        repository,
        f"releases/tags/{urllib.parse.quote(tag, safe='')}",
        token,
        allow_not_found=True,
    )
    if release is not None:
        raise ValueError("A release already exists for this tag")


def main():
    try:
        validate_release_target(
            tag=os.environ.get("RELEASE_TAG", ""),
            sha=os.environ.get("GITHUB_SHA", ""),
            repository=os.environ.get("GITHUB_REPOSITORY", ""),
            ref=os.environ.get("GITHUB_REF", ""),
            ref_name=os.environ.get("GITHUB_REF_NAME", ""),
            ref_type=os.environ.get("GITHUB_REF_TYPE", ""),
            ref_protected=os.environ.get("RELEASE_REF_PROTECTED", ""),
            workspace=Path(os.environ.get("GITHUB_WORKSPACE", ".")),
            token=os.environ.get("GH_TOKEN", ""),
        )
    except ValueError as error:
        print(f"Release target rejected: {error}", file=sys.stderr)
        return 1
    print("Protected release tag matches the exact source SHA; no release exists")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
