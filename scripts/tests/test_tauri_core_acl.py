"""Static ACL regression: dependency updates must not expand path/tray grants.

This is not a native Tauri authorization test. The expected commands were
reviewed against the pre-migration ACL manifest (blob 8057928).
"""

import copy
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
CAPABILITY = ROOT / "backend/capabilities/migrated.json"
MANIFEST = ROOT / "backend/gen/schemas/acl-manifests.json"
EXPECTED = {
    "core:path": {
        "resolve_directory", "resolve", "normalize", "join", "dirname",
        "extname", "basename", "is_absolute",
    },
    "core:tray": {
        "new", "get_by_id", "remove_by_id", "set_icon", "set_menu",
        "set_tooltip", "set_title", "set_visible", "set_temp_dir_path",
        "set_icon_as_template", "set_icon_with_as_template",
        "set_show_menu_on_left_click",
    },
}
ADDITIONS = {
    "core:path": ["resolve_external_bin"],
    "core:tray": [
        "set_icon_templated", "set_native_icon",
        "set_show_menu_on_right_click", "show_menu",
    ],
}


def commands_for(capability, manifest, namespace):
    """Expand selected commands and sets, rejecting missing IDs and cycles."""
    allow, deny = set(), set()

    def visit(identifier, ancestors):
        if identifier in ancestors:
            raise ValueError(f"cyclic permission: {identifier}")
        if identifier == "core:default":
            for member in manifest["core"]["default_permission"]["permissions"]:
                visit(member, ancestors | {identifier})
            return
        if not identifier.startswith(namespace + ":"):
            return
        name = identifier[len(namespace) + 1:]
        plugin = manifest[namespace]
        if name == "default":
            members = plugin["default_permission"]["permissions"]
        elif name in plugin["permission_sets"]:
            members = plugin["permission_sets"][name]["permissions"]
        else:
            permission = plugin["permissions"][name]
            allow.update(permission["commands"]["allow"])
            deny.update(permission["commands"]["deny"])
            return
        for member in members:
            visit(namespace + ":" + member, ancestors | {identifier})

    for entry in capability["permissions"]:
        identifier = entry if isinstance(entry, str) else entry["identifier"]
        visit(identifier, set())
    return allow - deny


class TauriCoreAclTests(unittest.TestCase):
    def setUp(self):
        self.capability = json.loads(CAPABILITY.read_text(encoding="utf-8"))
        self.manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))

    def assert_baseline(self, capability, manifest):
        for namespace, expected in EXPECTED.items():
            self.assertEqual(commands_for(capability, manifest, namespace), expected)

    def test_generated_capability_matches_authoritative_source(self):
        generated = json.loads(
            (ROOT / "backend/gen/schemas/capabilities.json").read_text(encoding="utf-8")
        )
        self.assertEqual(generated, {self.capability["identifier"]: self.capability})

    def test_explicit_grants_match_reviewed_baseline(self):
        self.assertNotIn("core:default", self.capability["permissions"])
        for namespace in EXPECTED:
            self.assertNotIn(namespace + ":default", self.capability["permissions"])
        self.assert_baseline(self.capability, self.manifest)

    def expanded_manifest(self):
        expanded = copy.deepcopy(self.manifest)
        for namespace, commands in ADDITIONS.items():
            plugin = expanded[namespace]
            for command in commands:
                name = "allow-" + command.replace("_", "-")
                plugin["permissions"][name] = {
                    "commands": {"allow": [command], "deny": []}
                }
                members = plugin["default_permission"]["permissions"]
                if name not in members:
                    members.append(name)
        return expanded

    def test_upstream_default_expansion_cannot_grant_new_commands(self):
        self.assert_baseline(self.capability, self.expanded_manifest())

    def test_broad_default_negative_control(self):
        legacy = {"permissions": ["core:default"]}
        expanded = self.expanded_manifest()
        for namespace, commands in ADDITIONS.items():
            self.assertEqual(
                commands_for(legacy, expanded, namespace) - EXPECTED[namespace],
                set(commands),
            )

    def test_unknown_permission_fails_instead_of_silently_disappearing(self):
        changed = copy.deepcopy(self.capability)
        changed["permissions"].append("core:path:allow-unknown-command")
        with self.assertRaises(KeyError):
            commands_for(changed, self.manifest, "core:path")

    def test_profile_management_is_not_exposed_by_new_app_permissions(self):
        allowed = commands_for(self.capability, self.manifest, "core:app")
        self.assertEqual(allowed, {
            "version", "name", "tauri_version", "identifier", "bundle_type",
            "register_listener", "remove_listener", "supports_multiple_windows",
        })
        for command in ("fetch_profile_identifiers", "remove_profile"):
            with self.subTest(command=command):
                changed = copy.deepcopy(self.capability)
                changed["permissions"].append("core:app:allow-" + command.replace("_", "-"))
                self.assertEqual(
                    commands_for(changed, self.manifest, "core:app") - allowed, {command}
                )

    def test_no_broad_filesystem_or_dialog_grant_returns_during_lock_refresh(self):
        non_core = [
            entry for entry in self.capability["permissions"]
            if not isinstance(entry, str) or not entry.startswith("core:")
        ]
        self.assertCountEqual(non_core, [
            {"identifier": "fs:allow-write-text-file", "allow": [{"path": "$APPDATA/dtc_log.json"}]},
            "shell:allow-open", "dialog:allow-save", "shell:default",
        ])
        self.assertEqual(self.capability["windows"], ["main"])
        self.assertIs(self.capability["local"], True)
        self.assertNotIn("remote", self.capability)

    def test_existing_event_and_window_defaults_retained(self):
        for name in (
            "core:event:default", "core:window:default", "core:webview:default",
            "core:app:default", "core:image:default", "core:resources:default",
            "core:menu:default", "core:window:allow-close",
        ):
            self.assertIn(name, self.capability["permissions"])


if __name__ == "__main__":
    unittest.main()
