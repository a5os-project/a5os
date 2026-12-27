# Horizon for GTK

`a5os-ui` provides the shared controls and visual defaults for A5OS apps.
The [gallery](examples/gallery.rs) is a Cargo example. Its note, appearance
switch and icon size are local to the window. Nothing is saved.

## Use in an app

Add `a5os-ui.workspace = true` to the app's dependencies. Call
`a5os_ui::init()` on the GTK thread at startup, then
`a5os_ui::style_window(&window)` for each GTK or libadwaita window.
The styles are embedded, scoped to `window.a5os` and loaded just below
GTK's application priority. App styles and user overrides take precedence.
See the [example in the API docs](src/lib.rs).

| Helper | Use |
| --- | --- |
| `header(title)` | A native title bar with a centered title that ellipsizes in the middle. Pack actions at either end. |
| `button(icon, tooltip)` | An icon-only action. A short verb phrase supplies both the tooltip and accessible name. |
| `menu_button(icon, tooltip)` | Attach a menu model with `set_menu_model` or custom content with `set_popover`. Give the latter the `a5os-popover` class. |
| `primary_button(label)` | A single prominent action for the page. For an existing button, pair `a5os-primary` with `suggested-action`. |
| `confirm_discard(heading, body)` | Present the native libadwaita dialog with its parent. Discard only on the `discard` response. The default action, Escape and close all cancel. |
| `empty_state(icon, title, detail)` | A decorative icon, accessible heading and wrapping description. An empty detail is hidden. Append a centered action if useful. |

Use `a5os-page` around page content, `a5os-card` for a related group,
`a5os-toolbar` for controls below the title and `a5os-status` for the
status strip. Keep the desktop font. Use `a5os-heading` (1.65 em) for
a page heading, `a5os-section` (1.15 em) for group headings and
`a5os-caption` (0.92 em) for short secondary labels. Apply `a5os-muted`
to supporting text. Assign heading roles separately from visual styles.

## Palette and geometry

Use CSS variables from [layout.css](src/layout.css),
[horizon.css](src/horizon.css) and [dark.css](src/dark.css).
For example, use `padding: var(--a5os-space-md)` for 12 px of inset.
The spacing suffixes `xs`, `sm`, `md`, `lg` and `xl` correspond to 4, 8, 12,
16 and 24 px. The `--a5os-radius-` suffixes `control`, `card` and `large`
give 10, 16 and 24 px corners.

| Variable | Day | Dusk | Role |
| --- | --- | --- | --- |
| `--window-bg-color` | `#f7f6fa` | `#1c1c29` | Page |
| `--window-fg-color` | `#242236` | `#f7f5ff` | Text |
| `--a5os-secondary` | `#625e71` | `#c0bdcf` | Supporting text |
| `--a5os-surface` | `#ffffff` | `#2a293b` | Cards, popovers and dialogs |
| `--a5os-outline` | `#dfdce5` | `#424155` | Separators |
| `--a5os-focus` | `#6650bd` | `#c3adff` | Keyboard focus |
| `--a5os-tint` | `#ff905f` | `#ffa176` | Primary fill with `#311a24` text |
| `--a5os-sunset` | `#a43811` | `#ffb18b` | Symbolic illustration |
| `--a5os-sky` | `#7661bf` | `#b7a3ff` | Header and menu tints |

Ordinary selection, switches and destructive actions keep native colors.
High contrast keeps the geometry and uses the desktop palette and focus
indicators. The gallery hides its decorative landscape in that mode.
The [120 ms transitions](src/motion.css) follow live changes to GTK's
`gtk-enable-animations`. Use GTK's own transitions for navigation so
they also honor reduced motion.

## App icons

The [nine original SVGs](../data/) use a 128 × 128 view box. Use flat
colors, simple silhouettes and a single identifying mark for each app.
Keep the large identifying shapes readable at 24 px. Use symbolic icons
for toolbar actions. The gallery embeds the SVGs directly so it can test
the source artwork independently of the installed icon theme.

Settings, Preview, Player, Editor, Calculator and Disks use their desktop IDs.
The source names `org.a5os.Files.svg`, `org.a5os.Lumen.svg` and
`org.a5os.ScreenCapture.svg` are relative links to the artwork in their
respective app packages. Edit the linked originals and preserve each app's
installed icon name when staging it.

The [desktop theme](../../packages/a5os-desktop/usr/share/icons/A5OS/) supplies
the other launcher icons. [The generator](../../packages/a5os-desktop/icons/build.py)
expands [16 px paths](../../packages/a5os-desktop/icons/paths) into symbolic
actions, status variants, folders and MIME icons during packaging. Each row
lists space-separated names, a stroke path and an optional solid path,
separated by vertical bars. [Aliases](../../packages/a5os-desktop/icons/aliases) map
additional desktop and toolkit names to those glyphs. Run
`/usr/bin/python3 -I tests/icons.py` from the project root to verify GTK
lookups and render the whole set.

## Verification

Run from the A5OS root with the workspace toolchain, GTK development
libraries, Xvfb, xauth, dbus-run-session, xdotool and ImageMagick.

```sh
cargo fmt --manifest-path apps/Cargo.toml --all --check
cargo clippy --manifest-path apps/Cargo.toml --locked --workspace --all-targets -- -D warnings
cargo test --manifest-path apps/Cargo.toml --locked --workspace
bash apps/ui/tests/gallery.sh
```

The [gallery check](tests/gallery.sh) uses private X11 and D-Bus sessions,
temporary XDG directories and memory-backed preferences. It exercises
typing, cancellation, discard, keyboard focus, the menu, empty state,
palette popover, icon sizes, live appearance changes and narrow scrolling.
The high-contrast run disables animations through a private GTK settings file.
GTK 4.24 can report a frame timing warning for the first X11 popover.
The check logs that warning and rejects other GTK warnings.

Inspect `dist/gallery/` for the 24, 32, 44 and 64 px icons, focus rings,
dialog, light and dark high contrast, and both ends of the 360 × 480 view.
Repeat the [application checks](../../docs/development.md#desktop-application-checks)
when shared behavior changes. Verify Wayland and screen readers separately.
