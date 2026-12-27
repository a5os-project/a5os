# Dash to Dock

The [GNOME Extensions release of Dash to Dock 111](https://extensions.gnome.org/extension-data/dash-to-dockmicxgx.gmail.com.v111.shell-extension.zip)
is stored unmodified for offline builds. Its SHA-256 is checked by the builder.
The archive includes upstream JavaScript, translations, documentation and
COPYING. See the [upstream project](https://github.com/ubuntu/dash-to-dock)
for source and build instructions.

The installed extension uses the system GSettings schema shared with Ubuntu
26.10. The upstream XML differs only in whitespace. A private compiled schema
would hide the A5OS defaults. Recheck schema compatibility on upgrade.
