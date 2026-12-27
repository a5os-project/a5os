# A5OS shared GTK controls

`a5os-ui` is the Rust library for native A5OS application windows. The
[component gallery](examples/gallery.rs) demonstrates each control with
a temporary note. It saves no data and ships only as a Cargo example.

## Use in an app

Add `a5os-ui.workspace = true` to the app's dependencies. Call
`a5os_ui::init()` once on the GTK thread before creating widgets, for
example in `connect_startup`. Call `a5os_ui::style_window(&window)` for
each window that should use the shared design. See the [API example](src/lib.rs).

| Helper | Use |
| --- | --- |
| `header(title)` | A GTK header bar with native controls. The centered title shortens in the middle when space is limited. Add actions with `pack_start` or `pack_end`. |
| `button(icon, tooltip)` | A symbolic action. Use a short verb phrase for the tooltip, which also supplies the accessible name. |
| `empty_state(icon, title, detail)` | A decorative icon, accessible heading and wrapping description. Pass an empty string to hide the detail. Append a centered action when useful. |

Use `a5os-toolbar` for additional controls below the title and
`a5os-status` for a status strip. A padded `a5os-page` can contain an
`a5os-card` group, an `a5os-heading` and `a5os-muted` explanatory text.
Pair `a5os-primary` with GTK's `suggested-action` on a single primary
button. Preserve native destructive, disabled, hover and focus states.

## Appearance

The [layout](src/layout.css) uses native fonts and scales type relative
to the desktop size. The [light palette](src/horizon.css) and
[dark overrides](src/dark.css) follow libadwaita appearance changes.
High contrast keeps the layout and uses the native palette. The library
embeds all CSS in the executable and scopes it to `window.a5os`. Application
CSS at GTK's normal application priority and user styles take precedence.

## Exercise changes

Run from the A5OS root with the workspace toolchain and GTK development
libraries. The graphical check also uses Xvfb, xauth, dbus-run-session,
xdotool and ImageMagick.

```sh
cargo fmt --manifest-path apps/Cargo.toml -p a5os-ui -- --check
cargo clippy --manifest-path apps/Cargo.toml --locked -p a5os-ui --all-targets -- -D warnings
cargo test --manifest-path apps/Cargo.toml --locked -p a5os-ui
bash apps/ui/tests/gallery.sh
```

The [gallery check](tests/gallery.sh) starts private X11 and D-Bus
sessions with a temporary home and in-memory preferences. It exercises
keyboard activation, typing and return navigation, switches the live
appearance with a pointer click, and compares rendered window colors.
Inspect `dist/gallery/{light,dark,contrast,narrow,note}.png` for clipping,
wrapping and focus visibility. Verify Wayland integration and screen
readers separately with the packaged application in a test session.
