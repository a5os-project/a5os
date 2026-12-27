# Screen Capture

Press **Print Screen**, choose **Take Screenshot** in Quick Settings or search for **Screen Capture**. The display under the pointer freezes before the selection controls appear. Drag to capture a region, click a window to capture its visible rectangle, or click empty desktop space for the whole display. A window capture includes anything covering that window.

| In the picker | Action |
| --- | --- |
| Tab or Shift+Tab, then Enter | Cycle through windows and capture the highlighted one |
| Ctrl+A | Capture the whole display, even with a maximized window |
| Hold Shift when releasing the mouse or pressing Enter | Edit before saving or copying |
| S, then drag | Select a scrolling area |
| Esc or Print Screen again | Cancel the selection |

The size next to the pointer is the exported size in pixels. By default the result goes to the clipboard and a private PNG in the **Screenshots** folder under Pictures. The notification offers **Open** and **Edit**. Editing from the notification saves a new file and leaves the original intact.

**For sensitive material, hold Shift during selection** and use the solid black Redact tool before exporting. This keeps the original off disk and out of the clipboard. You can also draw arrows, lines, boxes and ellipses, write or highlight freehand, number steps, place text and crop the image. Use Ctrl+Z and Ctrl+Shift+Z to undo and redo. Enter saves and copies, Ctrl+C only copies, Ctrl+S only saves and Esc discards the edit.

For a long page, select just the scrolling content. Leave space above or below for the controls. Scroll down slowly with plenty of overlap, then select **Done** or press Print Screen to review the result. Choose **Cancel** to discard it. Sticky headers, animation, repeated patterns or large jumps can prevent a match. Check the preview before exporting. Capture stops after two minutes and stitching is limited to 32,000 rows or 192 MiB of pixels.

## Desktop integration

The interaction follows [Omarchy’s screenshot tool](https://github.com/omacom/omasnap). The A5OS implementation uses Rust, GTK 4 and Cairo for selection, editing, stitching and PNG output. A GNOME Shell 51 extension obtains Wayland frames, supplies window coordinates, presents notifications and keeps the clipboard available after the picker exits. Its D-Bus method requests a visible picker. Image data travels through private pipes.

The Ubuntu session enables `screen-capture@a5os` by default. GNOME still handles screen recording, application portal prompts and the separate screenshot shortcuts for windows and displays. The picker follows the GNOME screenshot shortcut if you reassign it. Disable **Screen Capture** in Extensions to restore GNOME’s standard picker. You can enable it again there.

For scripts and custom shortcuts, use `a5os-screen-capture [smart|region|windows|scroll] [--copy|--save|--edit]`. Each invocation asks for an interactive selection. Scrolling always opens the editor for review. Set `A5OS_SCREENSHOT_DIR` in the desktop session environment before signing in to override the destination.

## Development

From the repository root, build and test in an isolated Ubuntu GNOME session.

```sh
(cd screen-capture && cargo fmt --check && cargo test --locked && cargo clippy --locked --all-targets -- -D warnings)
./a5os build
bash tests/screen-capture-default.sh
```
