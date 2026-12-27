#!/bin/sh
# Ubuntu Desktop Icons activates Nautilus for its private file operations
# API. Start the session's FileManager1 first so ShowItems and Properties
# consistently reach Files. Respect custom folder handlers and bus owners.
if [ "$(xdg-mime query default inode/directory)" = io.github.andershfranzen.Harbor.desktop ]; then
    gdbus call --session --timeout 5 --dest org.freedesktop.FileManager1 \
        --object-path /org/freedesktop/FileManager1 --method org.freedesktop.DBus.Peer.Ping >/dev/null || :
fi
exec /usr/bin/nautilus --gapplication-service
