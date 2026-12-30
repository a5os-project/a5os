# A5OS Dictation Indicator

When a compatible dictation service is running, a small indicator appears near
the bottom of the focused monitor. It shows loading, listening, transcription
and finishing. A recoverable notice disappears after 3.5 seconds. An error
stays until the service changes state. The level meter follows the published
levels while listening and hides with reduced motion.

The [GNOME 51 extension](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/dictation@a5os/)
watches the session bus name `com.canonical.Myna.Dictation` without activating
it. Only while the name has an owner and the session is unlocked does it run
`/usr/lib/a5os/dictation`. Shell draws a nonreactive overlay with no window,
keyboard grab or focus change. Lock, disable and owner loss remove the
overlay and close the helper's input pipe. The helper also exits on Shell
disconnect.

The Rust helper follows the [public indicator contract](https://github.com/canonical/myna/blob/main/specs/004-gnome-shell-indicator/contracts/dbus-interface.md)
at `/com/canonical/Myna/Dictation`. It registers with the current unique owner
to suppress duplicate fallback notifications and unregisters on exit.
It requests only `State`, `AudioRms` and `AudioPeak` with individual
`Properties.Get` calls. It filters `PropertiesChanged` by sender, path,
interface and property key. A private pipe carries fixed icon names, fixed
labels and a bounded meter reading to Shell. Free-form status messages,
captions and draft text never become labels. The indicator has no microphone,
transcription, clipboard, dictation control or recording functionality.

## Private session check

From the repository root, run

```sh
agent-job cargo test --locked --manifest-path desktop/Cargo.toml -p a5os-dictation
agent-job bash tests/dictation/check.sh
```

The [fixture](../../tests/dictation/observer.js) uses a mock publisher, temporary
home and settings, a private D-Bus and headless GNOME Shell at 1280 × 720
and 360 × 640. It checks focus and pointer handling, activity, level updates,
notice expiry, unexpected properties and senders, lock mode, disable,
re-enable and service loss. Pass an output directory as the first argument
to keep the captures. Set `A5OS_DICTATION_BINARY` to an extracted helper
to test a package build. This test never invokes a real dictation service
or locks a login session.
