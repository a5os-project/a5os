# A faster application overview for Ubuntu

See the [Start menu review](START-REVIEW.md) for the current desktop
workflow, fixes, regression tests and remaining hands-on validation.

**Sprint 1** — Tap Super, type an application name and press Enter. A5OS hides Show Apps and leaves Super+A unassigned. Standalone installations preserve the system grid settings. Disabling Lumen restores the stock overview shortcut. Super+1 through Super+5 switch to five fixed workspaces using Mutter’s built-in shortcuts, independently of Lumen.

**Sprint 2** — Search running windows by app and title across all five workspaces. Enter switches to a window or launches a closed app. Shift+Enter requests a new window. Prefix the search with `@` for windows only.

**A5OS integration** — A5OS installs Lumen and enables it by default in new Ubuntu sessions. Users can disable the extension independently of workspace switching. See [the working version](README.md) for installation and testing.

**Start** — Browse favorites and All Apps in list or grid form. Check physical displays and input devices before release.

Target Ubuntu 26.10, GNOME Shell 51 and Wayland first. Keep the Rust launcher usable without the bundled shell extension. Treat each milestone as useful on its own. Stop after the grid if testing shows that users prefer GNOME for window management.

## One interaction model

| User intent | Starting point | Default action |
| --- | --- | --- |
| Browse or search apps, windows and actions | Tap Super, click Start or press Super+Space | Open the centered Start menu with search focused. Type to filter and clear to return. |
| View workspaces | Press Super+Alt+Up | Open the A5OS workspace overview |
| Open an app | Type a name, keyword or abbreviation | Enter switches to an existing window or launches through GIO |
| Request a new window | Select a result for an installed app | Shift+Enter uses its desktop action or ordinary launch |
| Return to work | Type @ followed by a window title | Enter activates the window on its workspace |
| Find a file | Type / followed by search terms | Enter opens the selected result with its default app |
| Explore everything | Use ordinary text after enabling mixed results | Show immediate app matches, then separate Windows and Files groups |

Arrow keys move selection. Typing always reaches the search field. Escape clears a nonempty query first, then backs out of a section or dismisses. Repeating the launcher shortcut dismisses it. Keep the selected item by stable ID when results arrive. A late file result must never change what Enter activates. Keep the Start list in a fixed order even as usage changes.

## Architecture and ownership

- **Rust core** owns normalized application records, matching, ranking and result identity. Feed it plain records so tests and benchmarks can run without a display or session bus.
- **Linux adapter** uses GIO AppInfo and DesktopAppInfo for desktop entry precedence, localization, visibility, icons and launching. Watch AppInfoMonitor, coalesce changes and swap complete snapshots. Do not execute parsed Exec strings through a shell.
- **Rust GTK4 application** owns the window, keyboard handling, accessible widgets, icons, settings and provider coordination. Start with one single-instance process containing the core. Support session D-Bus activation and a separate explicit toggle action. Keep the process warm after dismissal, with a real Quit action. Track cold and warm costs separately.
- **GJS extension** owns shell entry points, focus handoff and access to Mutter windows. No indexing, ranking or blocking IPC in the shell. Keep private GNOME calls in one version-specific module.
- **Providers** start as built-in Rust adapters with query, cancellation, typed result and activation operations. Use GNOME SearchProvider2 where suitable. Defer a third-party plugin API until two real providers establish the requirements.

Prefer a bounded icon cache keyed by icon, size, scale and theme. Load visible items first. Keep GTK objects on the main thread. Move expensive work off the UI thread when measurements justify it. No telemetry, query logs or network dependency. Store only successful launch counts and recency locally, with an off switch and reset.

## Delivery sequence

### 1 · Search engine and command-line launcher

Ship a CLI with list, search and launch-by-desktop-ID operations. Start with a linear scan over precomputed normalized names, aliases, keywords, executable names and desktop IDs. Rank exact names above prefixes, word starts, substrings and fuzzy matches. Apply bounded usage bonuses within tiers and deterministic ties. Record why a match ranked where it did in a diagnostic mode.

**Done when** fixtures cover duplicate names, hidden entries, user overrides, localized names, missing icons and removed apps. Validate discovery against the installed desktop and launch a harmless test entry with arguments containing spaces. Benchmark the actual catalog and a synthetic 1,000-entry catalog.

### 2 · Standalone GTK4 launcher

Ship an installable desktop entry, single-instance activation and a compact searchable list. Include useful empty, no-match and launch-error states. Keep the launcher open on failure. Support mouse, keyboard, input methods, dark and light appearance, large text and screen readers. Start with normal window behavior under Wayland.

**Done when** the launcher works without the extension, repeated activation reuses one process, install and removal update the catalog, and launch, cancel and retry work without a mouse. Measure time to first usable frame and input-to-result latency.

### 3 · Optional GNOME integration

Intercept Mutter’s overlay-key signal only for a tap in the normal desktop. Preserve chords, sticky keys, the hot corner and stock overview behavior while the overview is open. Use asynchronous session D-Bus activation with a bounded timeout. If activation fails, show the stock overview and reject stale activation requests. Restore hooks and disconnect signals on disable.

The GNOME 51 application grid is shared with internal app selection flows. Keep those internal handlers intact. The A5OS package hides the dock entry and removes the shortcut. Its extension limits the overview to the picker while enabled. Revisit optional grid integration only after the standalone grid is ready.

**Done when** repeated toggles, immediate typing, launch, fallback, focus restoration, overview transitions and extension enable/disable pass in an isolated GNOME session. Check lock/unlock, input methods and multiple physical monitors before broad distribution.

### 4 · Browsable application grid — first public release

Start uses a single GTK ListView. Apps opens a list of All Apps, Pinned
and Frequent. All Apps and Pinned default to lists and offer an optional
GridView with Ctrl+G. Both layouts use the same search
catalog and selection. Favorites follow GNOME’s saved order, including
aliases. Pinning works from the actions menu or by dragging an installed
app to the dock. Missing favorites stay in the saved list.

**Done when** the grid works at 100%, 150% and 200% scaling, with long labels, keyboard-only navigation, touchpad scrolling and multiple displays. Compare repeated launch and browse tasks against stock GNOME. Publish the standalone package, optional extension, compatibility table and uninstall steps.

### 5 · Window and file search

Window search shipped in Sprint 2 ahead of the grid. The extension sends a snapshot with the Super request. It rechecks the launcher, focus, lock state and stable window ID before activation. Rust drops the snapshot on dismissal.

File search uses Harbor’s installed SearchProvider2 interface with the explicit `/` prefix, debouncing, cancellation and metadata for six rows. The launcher checks the selected URI and opens it through GIO or reveals it through FileManager1. This keeps activation independent of Harbor’s last-query cache, which other clients can replace. Offer mixed search as an opt-in once ranking and privacy behavior are tested.

**Done when** closing a selected window, renaming a file, losing D-Bus or receiving replies out of order cannot activate an unintended result. App search stays responsive with stalled providers.

### 6 · Redesigned Activities Overview

Prototype a shell-rendered workspace and window view using GNOME’s live window actors. Keep ranking in Rust and expose a versioned query interface only if this second frontend needs it. Compare the prototype with the standalone launcher plus stock Super. Test keyboard navigation, animations, workspace moves, monitor layouts and frame times. Keep the new overview optional.

**Decision gate** — Proceed only if users can find and switch windows faster without losing reliable workspace management. If the prototype needs extensive private shell modifications, retain the standalone launcher and stock overview.

### 7 · Independent desktop components

Choose the next component from observed friction. A searchable window switcher could reuse window activation and ranking. A command palette could reuse providers and keyboard navigation. Give each component its own enable switch, uninstall path and performance budget. Avoid requiring the whole collection to use one tool.

## Validation and release criteria

Record hardware, session, scale, catalog size, build profile and GNOME version. Compare the same tasks on the same machine. Use release builds, report median and p95 over at least 50 warm repetitions and report fresh-process starts separately. Distinguish application-side timings from visible frame timings.

| Metric | Provisional goal | Measurement |
| --- | --- | --- |
| Matching 1,000 apps | p95 under 5 ms | In-memory query through ranked results |
| Warm open | p95 under 50 ms | Shortcut to first usable frame, including IPC |
| Typing | p95 under 33 ms | Key event to displayed app results |
| Hidden launcher | No periodic polling | Idle CPU and wakeups over five minutes |
| Memory | Establish a baseline in stage 2 | Proportional set size after 100 open/close cycles, check for growth |
| Search relevance | Expected app in top three for at least 90% of curated queries | Versioned query set covering abbreviations, keywords and localized names |

These are targets, not measured results. Use isolated fixtures for automated tests, a private D-Bus session for activation tests and a disposable GNOME Wayland session for shell integration. An Xvfb smoke test alone cannot validate Wayland focus. Test installation and removal on a clean user account before release.

## Next validation

Repeat cold and warm starts on physical hardware with a full user session. Measure memory after 100 toggles, test screen readers, multiple keyboard layouts and multiple monitors. Keep the 51-only extension version gate until another GNOME version passes the same suite.
