# A5OS title bar for Spotify

The Linux player uses Chromium Embedded Framework (CEF) Views. This optional
adapter creates the title bar with the same toolkit inside the player's first
window. It leaves the Spotify menu available, reserves a drag region, and uses
the A5OS symbolic icons at 1× and 2×. Buttons call the window's own actions.
The adapter does not use the browser DOM or request additional
Flatpak permissions. As native code loaded into Spotify, it runs with the
same access as the player.

The default [launcher helper](../../packages/a5os-desktop/usr/share/a5os/frames.py)
keeps the existing image theme unless a local build of `spotify-bar.so` is
placed beside the helper. The native bar is limited to the reviewed x86-64
stable Flatpak deployment of Spotify 1.2.95.453. Its launcher sets
`LD_PRELOAD` only inside that Flatpak invocation. The original app files are
mounted read-only under `/run/parent/app`. The library also checks the CEF
API version, platform hash and upstream commit before changing the window
delegate. Other apps continue to use their existing frames.

## Local build

Use the `include` tree from the official [CEF 146.0.10 Linux x64 minimal SDK](https://cef-builds.spotifycdn.com/cef_binary_146.0.10%2Bg8219561%2Bchromium-146.0.7680.179_linux64_minimal.tar.bz2).
The build verifies the header tree, embeds the installed A5OS action icons
and links against no separate copy of Chromium. Use an ordinary account
and a private directory for the output.

```sh
python3 -I desktop/frames/build.py "$SDK_ROOT" /usr/share/icons/A5OS/scalable/actions "$OUT/spotify-bar.so"
python3 -I tests/frames.py
```

Test with a temporary home, private session bus and a Wayland compositor with
X11 disabled. Stage the helper and library together. In a copy of the Flatpak
desktop entry, replace the `/usr/bin/flatpak run` prefix with
`/usr/bin/python3 -I /absolute/path/to/frames.py run com.spotify.Client`.
Keep the original flags, ID and file forwarding arguments. Launch the staged
entry. Without signing in, check the top-left menu, drag, edge resize,
maximize, restore, minimize and close. Check another launch with the library
absent. Never update the deployment pin without reviewing the app layout and
repeating these checks.

To return to the previous themed frame, move the library out of the helper
directory and quit and reopen Spotify. To bypass both customizations,
fully quit Spotify and run `flatpak run com.spotify.Client`.
