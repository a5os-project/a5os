# Harbor

Harbor is the default file manager for A5OS. It is an independent Rust application built on GTK 4, libadwaita and GIO. It contains no Nautilus source code and runs without linking to Nautilus. Desktop services, toolkits, system artwork and Rust dependencies retain their own licenses.

![Harbor in grid view](docs/grid.png)

## Open files and folders

Launch **Harbor** from the app grid or run `harbor ~/Documents`. An open tab for that folder is reused. Multiple locations open as tabs in a new window. A local regular file is selected in its parent folder.

| Task | Shortcut |
| --- | --- |
| Edit location and complete a path | Ctrl+L, then Tab |
| New tab or window | Ctrl+T or Ctrl+N |
| Close or reopen tab | Ctrl+W or Ctrl+Shift+T |
| Parent, back or forward | Alt+Up, Alt+Left or Alt+Right |
| Search this folder | Ctrl+F or type in the file view |
| Search Home in a new tab | Ctrl+Shift+F |
| Grid or list | Ctrl+1 or Ctrl+2 |
| Show hidden files | Ctrl+H |
| Select by pattern | Ctrl+S |
| New folder | Ctrl+Shift+N |
| Rename selection | F2 |
| New folder with selection | Ctrl+G |
| Preview or properties | Space or Alt+Enter |
| Previous or next preview | Left or Right |
| Full-screen preview | F or F11 |
| Bookmark | Ctrl+D |
| Copy location | Ctrl+Shift+C |
| Undo or redo | Ctrl+Z or Ctrl+Shift+Z |
| Keyboard shortcuts | F1 |

Use `harbor --select PATH...` to reveal items grouped by parent folder, `harbor --new-window PATH` for another window, and `harbor --quit` to close browser windows. The `--file-manager` option requests the freedesktop FileManager1 name when available. Adding `--no-default-window` starts the service without opening Home.

## Everyday workflows

- **Views**. Choose **Remember View for This Folder** in the sort menu to keep a local folder’s layout, zoom, list columns and sort order separate. **Use Shared View Settings** clears its override. Configure thumbnails, captions, item counts and expandable lists in Preferences.
- **Search**. Search words in any order. [Filter by general category](docs/search.png) or search the list of registered MIME types. Select a relative period or calendar day using modified, created or accessed dates. Filters work without a filename query. Turn on **File contents** for indexed and local document text.
- **Transfers**. Within the same filesystem a drag normally moves items. A different filesystem normally gets a copy. Use Ctrl to copy, Shift to move, Ctrl+Shift to link or Alt to choose. Holding over an unselected folder opens it when enabled. The progress menu shows the current file and item count. Closing the browser lets an active operation finish in a separate progress window.
- **Organization**. Drag onto Starred or choose **Star**. Right-click Starred for **Import GNOME Stars**. Bookmark edits update the shared GTK list. Drag bookmarks to reorder them.
- **Rename**. Select multiple files and press F2. Use a pattern such as `Trip ###` or replace text. Number by selection, filename or available dates. The Add menu offers shared tags such as artist and photo capture date. Check the preview before applying.
- **Archives**. Open a local ZIP, TAR, 7z or RAR to extract it next to the original. This can be disabled in Preferences. Use **Open With** to choose an archive viewer. **Extract to…** and **More Actions → Compress…** accept remote inputs and require a local destination.
- **Scripts**. The Scripts menu discovers executables under `$XDG_DATA_HOME/harbor/scripts` and `$XDG_DATA_HOME/nautilus/scripts`. Run only scripts you trust. Harbor runs them as your user with local selections as arguments. It supplies `NAUTILUS_SCRIPT_SELECTED_FILE_PATHS`, `NAUTILUS_SCRIPT_SELECTED_URIS` and `NAUTILUS_SCRIPT_CURRENT_URI`.

![Harbor in list view](docs/list.png)

## Build and installation

Use Rust 2024 edition tooling and the checked-in lockfile. On Ubuntu 26.10, install `cargo`, `rustc`, `pkg-config`, `libgtk-4-dev`, `libadwaita-1-dev`, `libarchive13t64` and `desktop-file-utils`. Harbor targets GTK 4.16 or later, libadwaita 1.6 or later and Linux libarchive.so.13.

GVfs and its backends provide network browsing, Recent, mounts and Trash. The GNOME desktop thumbnail factory uses installed thumbnailers and the desktop cache. Optional tools include Poppler utilities for PDF text, metadata and previews, ffprobe for media tags, GTK media backends and codecs for playback, and TinySPARQL and LocalSearch for indexed content.

```sh
cargo build --locked --release
./install.sh
```

The standalone installer places Harbor in `~/.local/bin` and registers its launcher, icon, GNOME Shell search provider and D-Bus service under the user data directory. It leaves the existing default folder handler in place. Harbor settings, stars and tracking records live in `$XDG_CONFIG_HOME/harbor`, normally `~/.config/harbor`. Explicit bookmark edits write `$XDG_CONFIG_HOME/gtk-3.0/bookmarks`. Star import reads a disposable copy of the GNOME database.

For distribution, run `./a5os build` from the [A5OS root](../README.md). The [Debian builder](scripts/build-deb) stages `/usr/bin/harbor` and its desktop files. Both A5OS profiles install it. The desktop package supplies the Ubuntu session's folder association, dock pin, search defaults and FileManager1 activation. A user’s explicit preferences can override system defaults.

## Verification

Run the following from the Harbor directory. On workstations with `agent-job`, prefix the build and suite commands with it.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked isolated_trash_round_trip -- --ignored
cargo test --locked gvfs_archive_round_trip -- --ignored
cargo build --locked --release
shellcheck install.sh scripts/build-deb tests/*.sh
tests/cut.sh
for mode in basic groups filters content archive folder-view remote remote-auth hover preview; do
    tests/desktop.sh target/release/harbor "$mode"
done
for test in defaults integration drops wayland wayland-drop; do
    tests/"$test".sh target/release/harbor
done
(cd .. && ./a5os build && bash tests/harbor-default.sh)
```

The separate Trash, archive and clipboard tests include isolated child processes. Desktop tests create temporary homes and private D-Bus sessions. The X11 suite requires Xvfb, xauth, Openbox, xdotool, xprop, PyGObject, Python Cairo and Poppler. For screenshots, install ImageMagick and set `HARBOR_SCREENSHOTS` to an absolute output directory. Network tests use a disposable loopback WebDAV server. The Wayland tests run headless GNOME Shell with private Mutter input and AT-SPI. The defaults tests expect the surrounding A5OS project.

## GNOME Files 51 compatibility

The tests cover the workflows below. Complete feature parity has not been established.

| Area | Implemented workflows | Known limits or further verification |
| --- | --- | --- |
| Navigation | Windows, tabs, folder reuse, paths, history, bookmarks, grid and expandable lists, per-folder views | Manual screen-reader review and uncommon keyboard layouts remain outstanding. |
| Search | Multiword names, recursion policy, date and type filters, indexed text, local text, PDF and Office text | Direct scans limit text to 8 MiB, documents to 32 MiB, parsed text or XML to 8 MiB and PDF pages to 100. Index coverage varies. |
| Shell search | Ranked recursive matches, GIO names and icons, cancellation, launch and reveal | At most 24 results within a 450 ms walk plus up to 150 ms for optional index lookup. Direct Shell content fallback covers text up to 2 MiB. |
| Organization | Shared GTK bookmarks, stars, Recent, Trash, templates, batch rename, date and media tokens | GNOME star import is one-way. Offline move recovery searches a limited area and needs an unambiguous file identity. |
| Operations | Copy, move, cut feedback, links, conflicts, folder merge, progress, cancellation, undo and redo | Jobs serialize per window. History belongs to that window and depends on backend identity and Trash support. Permanent deletion is irreversible. Cancellation can leave completed items. |
| Archives | ZIP with optional AES, TAR and compressed TAR variants, 7z, RAR extraction, standalone compressed streams and other libarchive readers | Output is local. Encrypted 7z and RAR, multipart sets, links and special entries are unsupported. |
| Properties and preview | Permissions, ownership, filesystem capacity, media and document metadata, app selection, custom icons and multipage PDF preview | Capabilities depend on permissions, codecs, backend and file type. |
| Networking and devices | GVfs browsing, authentication, transfer both ways on loopback WebDAV, mount and unmount controls | Physical drive ejection, encrypted volumes and other server authentication methods need hardware or service tests. |
| Desktop integration | FileManager1, SearchProvider2, executable scripts, X11 and native GTK Wayland file drops in both directions | No native Nautilus extension ABI. Third-party desktop extensions need separate checks. |

![Batch rename preview](docs/rename.png)

![Expanded folder in list view](docs/tree.png)
