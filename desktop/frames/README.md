# A5OS title bars for Chromium Embedded Framework

Some Wayland clients use Chromium Embedded Framework (CEF) Views to draw
their own blue window frame. The A5OS session package ships an amd64 adapter
that builds a header inside the first top-level window with the same toolkit.
It uses the initial window title, A5OS symbolic icons at both scales and the
window's own actions. Spotify gets extra space for its top-left menu.
Applications that request a frameless window keep their own controls.

The [launcher helper](../../packages/a5os-desktop/usr/share/a5os/frames.py)
checks the primary Flatpak command, architecture and both original frame
packs. It looks for the CEF platform API hash in the library without loading
app code on the host. A missing hash selects the image theme. A match lets
the launcher cache the adapter by deployment and adapter digest in the user
runtime directory. The launcher sets `LD_PRELOAD` only inside that Flatpak
invocation. The original files remain read-only at `/run/parent/app`.

The adapter runs with the application's permissions. Before changing the
window delegate it checks the client's active API version, platform hash,
required functions and delegate size. If any check fails, CEF draws its own
window. Compatible builds work across upstream commit changes. Spotify uses
CEF's experimental API, so even an unchanged version number can accompany a
different binary interface. A new interface needs a matching adapter.

Unknown artwork keeps its original appearance. To bypass both changes,
fully quit the application and start it directly, for example with
`flatpak run com.spotify.Client`.

## Build and verification

The offline build uses a generated subset of the public Linux x64 C API
and the A5OS icon sources. Use a private output directory.

```sh
python3 -I desktop/frames/build.py "$OUT/cef-bar.so"
python3 -I tests/frames.py
```

For maintenance, use the unmodified include tree from the official
[CEF 146.0.10 Linux x64 minimal SDK](https://cef-builds.spotifycdn.com/cef_binary_146.0.10%2Bg8219561%2Bchromium-146.0.7680.179_linux64_minimal.tar.bz2).
The generator verifies the header tree before emitting declarations.
Compare both builds with the same compiler and environment.

```sh
python3 -I desktop/frames/sdk.py "$SDK_ROOT" > "$OUT/cef146.h"
cmp desktop/frames/cef146.h "$OUT/cef146.h"
python3 -I desktop/frames/build.py "$OUT/full.so" "$SDK_ROOT"
cmp "$OUT/cef-bar.so" "$OUT/full.so"
```

Test with a temporary home, private session bus and a Wayland compositor with
X11 disabled. Stage the helper and library together. In a copy of the Flatpak
desktop entry, replace the `/usr/bin/flatpak run` prefix with
`/usr/bin/python3 -I /absolute/path/to/frames.py run com.spotify.Client`.
Keep the original flags, ID and file forwarding arguments. Test a cold launch
without signing in. Check the menu, drag, edge resize, maximize, restore,
minimize and close. Repeat with a second CEF client and verify that a client
requesting its own frame keeps it. Repeat these checks when adapting to a new
CEF interface. Keep the launcher hash in sync with the generated header.
