# OBDium patch: `i-slint-backend-winit` 1.19.1

Source: the published Slint 1.19.1 crates.io archive, SHA-256 `2d170c0918bd38f3afd3dcced2056f8741b8652867ab2554d58a47ad870eab09`. Upstream package: <https://github.com/slint-ui/slint/tree/v1.19.1/internal/backends/winit>.

## Local changes

- The `wayland` feature selects Winit's `wayland-csd-adwaita-crossfont`
  backend. This removes the `ab_glyph -> owned_ttf_parser -> ttf-parser`
  edge while retaining Wayland client-side decorations. The paired
  `sctk-adwaita` patch selects crossfont 0.9.0. Both paths use
  `yeslogic-fontconfig-sys` 6 to avoid duplicate native fontconfig links.
  The Linux build requires FreeType and Fontconfig development files.
- The manifest pins zbus 6.12.0 with `default-rt` and `proxy`.
  `xdg_desktop_settings.rs` adapts the XDG portal queries to zbus 6.
  Tests include direct and legacy variant shapes, GNOME and KDE
  millisecond values and a fallback limited to an unknown method.
  See [the migration](https://github.com/croquete1/obdium/commit/95ff551768cdd05a645f16d3c505037368920f40)
  and [the portal tests](https://github.com/croquete1/obdium/commit/8e7f611a66de310d4fa8142f99401d08a2c1aa90).
- [Issue #441](https://github.com/croquete1/obdium/issues/441) covers
  `accesskit.rs`. Slint 1.19.1 provides one expansion callback.
  For OBDium combo boxes and panel buttons this callback toggles the
  open state. The adapter retains the requested direction and checks
  visibility, enablement, explicit action support, expandability and
  current state before invoking the callback. A stale duplicate must
  never invert the state. Collapse never dispatches a generic click.
  The corresponding handlers in `ui/choice.slint` and `ui/main.slint`
  must be reviewed together with this change. Exercise both directions
  with `scripts/tests/slint_windows_choices.ps1` on a private profile.

## Provenance and removal

The upstream licence expression and notices are retained. OBDium uses
the GPL-3.0-only option. The archive comparison uses the committed file
bytes before any platform line-ending conversion. Apart from this note,
the only differences in retained files are the manifest and the two
Rust sources listed above. Cargo cache markers and crate-local lockfiles
are omitted. No upstream repository or Cargo registry sources are edited.

Recheck these differences when upgrading Slint. Retire each patch once
the equivalent upstream behaviour has passed the relevant Windows and
Linux checks. In particular, if separate expand and collapse callbacks
become available, migrate both UI handlers in the same change.
