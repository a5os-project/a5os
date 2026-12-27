#!/bin/bash
set -eu
[[ "$WAYLAND_DISPLAY" == lumen-test && "$GSETTINGS_BACKEND" == keyfile ]]
# The GTK test client owns the real windows. Desktop launches leave markers
# so the test can distinguish switching, normal launch and the desktop action.
entry="$XDG_DATA_HOME/applications/io.github.lumen.Paperclip.desktop"
cat > "$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Paperclip
Exec=/usr/bin/touch "$HOME/ordinary"
Icon=accessories-text-editor
StartupNotify=false
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec=/usr/bin/touch "$HOME/new-window"
DESKTOP
desktop-file-validate "$entry"
