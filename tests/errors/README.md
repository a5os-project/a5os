# Application errors

GNOME Shell 51 creates one CloseDialog on the unresponsive window. The
Errors component of system@a5os decorates that dialog, labels it for
assistive technology and leaves the translated text, focus, shortcuts,
responses and liveness checks with GNOME. Disabling the extension removes
the decoration even while a prompt is visible.

Ubuntu 26.10 delivers crash reports through update-notifier-crash.path.
The service drop-in keeps the original path trigger and autoreport guard.
For a pending user report in an active A5OS session, crash-dialog.py loads
Ubuntu’s installed apport-gtk frontend and styles its own GTK 3 widgets.
Apport still selects and marks reports, manages consent, offers details
and handles relaunch. Shell receives no report content. There is no
additional file monitor, notification or upload path.

If the extension is inactive, the session is unavailable, Ubuntu has no
pending user report or the frontend cannot be prepared, Ubuntu’s original
notifier handles the event. The adapter never runs a second notifier once
Apport starts processing reports. System reports and manual ubuntu-bug
launches retain Ubuntu’s normal handling. Recheck the notifier’s Whoopsie
and checkreports gates and the GTK widget IDs when updating Ubuntu.

## Private session

Run from the checkout root with GNOME Shell 51, update-notifier, apport-gtk
and the desktop test dependencies installed.

```sh
agent-job bash tests/errors/check.sh dist/errors
```

The test validates the service drop-in and uses temporary homes, settings,
private D-Bus and headless Wayland at 1280 × 720 and 360 × 640. A test-only
observer requests a real GNOME close dialog for a fixture window and records
the responses to Escape and Enter. It checks duplicate prevention, accessible
labels, light, dark and high contrast styles, and opt-out while visible.

A synthetic crash in a private APPORT_REPORT_DIR exercises Apport’s own
report loop with reporting allowed and disallowed. The test dismisses the
dialog without collecting or sending data and checks that Apport skips the
seen report. The notifier policy commands and fallback are mocked separately.
Screenshots go to the optional output directory.

Use a disposable Ubuntu guest to check an actual process hang or crash,
systemd path activation, screen reader speech and production reporting
preferences. Never submit the fixture to an external reporting service.
