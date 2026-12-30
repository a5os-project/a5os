# A5OS Session

The [session package](../../packages/a5os-session/) supplies everything that
makes up the A5OS login session on GNOME 51: the Wayland entry, the
`gnome-session` definition, the systemd user target, the
[GNOME Shell mode](../../packages/a5os-session/a5os.json) and the portal
preferences.

| Setting | Value |
| --- | --- |
| Session ID and Shell mode | `a5os` |
| `XDG_CURRENT_DESKTOP` | `A5OS:GNOME` |
| `XDG_SESSION_DESKTOP` | `a5os` |

Desktops are matched in order. Anything without an A5OS value, such as a
Mutter default or a portal, falls back to GNOME's own. GSettings overrides use
the `:A5OS` suffix. File names use lower case, such as `a5os-mimeapps.list`,
`a5os-portals.conf` and `a5os-xdg-terminals.list`, and live in the standard
system directories.

A few GNOME launchers open A5OS applications instead. Their replacements are in
`/usr/share/a5os/applications`. A [login script](../../packages/a5os-session/zz-a5os-session.sh)
puts that directory first in `XDG_DATA_DIRS` in this session only. Debian has no
such hook of its own. Accounts whose login shell does not read `/etc/profile.d`,
such as Zsh, see the stock launchers next to the A5OS ones.

The mode file is fixed, so nothing is generated at installation or login. The
Rust program in this directory embeds the same file. `session verify` compares
the installed mode and checks the metadata and entry point of each component.

GNOME owns authentication, window management, keyboard grabs and panel actors.
The Rust dock and tray use Shell bridges for those APIs. A5OS provides its own
settings schema. The dictation indicator reports activity from an existing
provider. No speech recognition engine is bundled.

## Testing

Run these as an ordinary user at the repository root. They use disposable
Debian roots and change nothing on the host.

```sh
tests/debian/run --online cargo test --locked --manifest-path desktop/session/Cargo.toml
bash tests/check.sh
```
