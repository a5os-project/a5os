# Lumen as the A5OS Start menu

## Implemented changes

[Start](README.md#start-menu) opens with search focused above the original
list of sections, with Windows and Files added below Apps. Dock favorites
and frequent apps live under Apps. Files includes file search, recent
documents and configured folders. The [desktop preview](../artwork/previews/lumen-start.png)
shows the default list in a private Wayland session. See the
[verification guide](README.md#verification) for the automated checks.

| Review finding | Implementation and regression check |
| --- | --- |
| Startup could launch the wrong item | [Shell](extension/extension.js) hands navigation to the [launcher](crates/launcher/src/ui.rs) with the matching query. The [selector](tests/gnome/selector.py) verifies the actual app ID and desktop action across focus changes, edits, refresh and disable. |
| App names could expose snippets | [Action tests](tests/actions.py) cover Clip Studio, the explicit `clip:` prefix, manual saves, private content and clearing. |
| Keyboard and pointer access differed | [Result actions](crates/launcher/src/ui/context.rs) share activation paths. The [interaction test](tests/interaction.py) covers long press, right-click, keyboard access, AT-SPI, live switches and a scrollable large-text review. |
| Settings and search disagreed | [Shared routes](../apps/settings/src/routes.rs) and [versioned queries](../apps/settings/tests/search-v1.tsv) cover both Home and sections. |
| File results were hard to identify or continue | [File search](crates/launcher/src/files.rs) retains the extension, distinguishes folders, recovers exact local URIs after metadata loss and offers continuation in Files. The [provider tests](tests/actions.py) exercise interruptions and overlapping requests. |
| The UI outlived its owner or policy | [Idle tests](tests/gnome/idle.py) check clipboard ownership. [Session tests](tests/gnome/policy.py) check denial, retry and changing policy on a private bus. |
| Home gave no direct access to pins or folders | [Home tests](tests/home.py) verify pin order, layout, letter navigation, configured folders and privacy changes. The [packaged session](tests/gnome/start.py) checks focus, navigation and launches with the dock. |

The original review below records behavior before these changes. It covers
Ubuntu 26.10, GNOME 51, the Rust launcher, search, Shell, dock, Settings
and Harbor. Three reviewers used disposable accounts or temporary homes,
private buses and synthetic apps and files. The [measurements](../docs/performance.md#lumen-search-and-startup)
distinguish the old and new implementations.

## Original review

The ten-entry menu devoted three places to Install, Remove and Update.
It gave none to favorite apps or folders. The priority was to keep immediate
typing while making everyday tasks discoverable on a fresh account.

## Everyday tasks

| What someone wants to do | Behavior at review time | What to improve first |
| --- | --- | --- |
| Open a familiar app | Type a name and press Enter, or use a dock pin. | Show the same pins on Start. Make Pin and Unpin available by keyboard and pointer. |
| Find an app without knowing its name | Apps lists installed applications alphabetically. Search also matches keywords. | Label the entry All Apps and add letter navigation. On a miss, offer to search Software. |
| Resume work | Search open windows with `@`. An ordinary app result can also return to a running instance. | Make Windows visible as a search option. Give New Window a pointer action. |
| Open Downloads or a recent document | Open Files and navigate, or use `/` and part of a filename. | Add folder shortcuts and a way to continue a file search. Respect the account’s history settings. |
| Adjust the desktop | Browse Style, Setup and Toggle or guess a search term. | Give Settings a clear entry point and share its panel names and synonyms. |
| Manage an installed app | Remove opens the installed list in Software. The user must find the app again. | Offer app details from a result where Software can resolve the desktop ID. Leave removal and its confirmation in Software. |
| Switch accounts or finish work | Setup has user settings. System offers Lock Screen, Log Out, Restart and Shut Down. | Keep account and power controls visible. Include Suspend and Switch User where supported. |

## What to keep

- The Start button, Super and Super+Space open the same UI. Escape clears a
  query, backs out of a section and closes Start in predictable steps.
- An app result can return to an existing window across workspaces. Shift+Enter
  requests a new window. The [Shell bridge](extension/extension.js) rechecks
  window identity when switching. Keep the explicit window scope and workspace
  filter, including `@3`.
- [Catalog refresh](crates/launcher/src/catalog.rs) respects hidden desktop
  entries and personal overrides. The [launcher](crates/launcher/src/ui.rs)
  preserves a selected item by identity across refreshes. Dragging to the dock
  reuses existing pins. Keep these properties when adding favorites.
- Calculations run locally. [File search](crates/launcher/src/files.rs) is
  opt-in and cancellable. [Snippets](crates/launcher/src/clips.rs) require an
  explicit save and stay in memory. Keep ordinary searches local and private.

## What changed for power

Previously a user could choose Restart, confirm in Lumen or the power menu,
and then confirm again in GNOME. Start → System and Super+Escape now send
Restart and Shut Down directly through GNOME. An exact command such as
`reboot` or `shut down` followed by Enter in the launcher does the same.
Partial matches require a selection. Before this change `resta` or `off`
could select a power action automatically in a small catalog. A pending
Enter from Shell during startup cannot activate an immediate power action.

The [Ubuntu session default](../packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override)
skips the ordinary GNOME end-session prompt, including for logout from other
apps. Personal settings win. GNOME still checks application inhibitors and
authorization. Lumen and the A5OS power menu still review Log Out. The
power menu keeps Cancel focused and asks before Suspend. Terminal commands
still need explicit approval. See [the preference and tradeoffs](../tests/power/README.md#session-preference).

## Reproduced issues, in priority order

### 1. The first launch can open the wrong app

On private Wayland, press Super, immediately type a query with two matches,
press Down and Enter before the launcher gains focus. The first app opened.
After focus, the second opened. Likewise Tab then Enter ignored New Window
during startup. The [temporary Shell entry](extension/extension.js) forwards
text and submission. It drops result navigation before the GTK list takes over.

Carry navigation and alternate-action choices with the corresponding query
through the handoff. Clear them on edits and cancellation. If a target is
ambiguous, leave the results visible. Extend the [selector test](tests/gnome/selector.py)
to compare the launched desktop ID and action before, during and after focus
transfer, including delayed startup and a live catalog refresh.

### 2. Ordinary app searches can reveal saved text

With a fixture named Clip Studio installed, typing `clip studio` at Home
searched private snippets. With a matching snippet, Enter copied it. Without
one the app appeared to be missing. Apps → Clip Studio worked.
[Search dispatch](crates/launcher/src/ui.rs) reserves the entire `clip `
prefix before looking in the catalog.

Make saved snippets a clearly labeled mode. Let `clip` offer **Search saved
text** and enter that mode on selection. Preserve a documented explicit
shortcut and keep the existing manual-save limits. Test that a normal app
query never reveals or copies a saved snippet, even if it matches the name.

![Five examples of search results with test data](assets/start-review.png)

### 3. Keyboard alternatives and long content are hard to use

[Result actions](crates/launcher/src/ui.rs) appear as Enter and Tab labels.
There is no equivalent pointer control for Show in Files, Copy Equation,
Remove snippet or New Window. Identically named test apps were impossible
to distinguish in the [row renderer](crates/launcher/src/rows.rs).
AT-SPI reported selection changes on unnamed list items while focus stayed
in the entry. At 1280 × 720 with a 22-point font, reviewing a 241-character
command produced a 388 × 861 window. The bottom of the command was offscreen.

Offer the same action menu on right-click, long press, Menu and Shift+F10.
Keep the existing fast keys. Show source or desktop ID only on name collisions.
Expose the active row, scope, switch state and action to assistive technology.
Keep review text scrollable within the available work area with Cancel and
the action always reachable. Verify the last character before execution,
Escape, large text, high contrast, keyboard-only use and spoken output in Orca.

### 4. Search and Settings disagree

In the fixture, `touchpad`, `notifications` and `print` missed their settings
destinations. `blu` ranked generic Settings above Bluetooth. `wifi` worked in
Home and missed in Setup. Wallpaper appeared twice. Updates and System Updates
opened the same page. [Exact shortcuts](crates/launcher/src/actions.rs),
[section titles](crates/launcher/src/menu.rs) and [Settings keywords](../apps/settings/src/main.rs)
are maintained separately.

Share route IDs and aliases. Rank a specific panel above generic app keywords,
keep exact app names easy to reach and deduplicate by destination. Exercise
the same queries from Home and the relevant section. Preserve the difference
between Update, the section, and Updates, the Settings destination. Use a
versioned query list including localized names and spelling variants.

### 5. File search stops too soon and hides identifying details

Ten test matches produced six nearly identical rows with truncated names and
parent folders. Enter during a slow lookup silently did nothing. A provider
that returned IDs and then lost metadata produced “No matching files”.
[Harbor](../harbor/src/desktop.rs) shares its last-result cache across callers.

Keep six quick matches and offer **Search all in Files** via Harbor’s existing
`LaunchSearch`. Preserve file extensions and show the nearest distinguishing
parent folder. Offer the full path on selection. Distinguish stale metadata
from an empty search. Give immediate feedback on early Enter and never open
a different query’s result. Test provider interruption, renamed files,
overlapping searches from two clients and continued search in Files.

### 6. State can outlive the UI or fall out of date

| Reproduction | Proposed fix and regression check |
| --- | --- |
| Change Do Not Disturb elsewhere while its row is visible. The old state remained and Enter reversed the external change. | Observe the [setting](crates/launcher/src/menu.rs) only while the row is bound. Update its state and accessible description without moving selection. |
| Disable the extension with Start open or during a delayed startup. The old menu stayed open or appeared after disable. | Cancel the matching [Shell request](extension/extension.js) and dismiss its menu. Leave a standalone launch alone. Test both cases and re-enable. |
| Copy a calculation, wait 124 seconds, replace the clipboard from another client and wait another 124 seconds. With no snippets the process was still running. | The [one-shot idle timer](crates/launcher/src/ui.rs) expires while Lumen owns the clipboard. Rearm on ownership loss without reading content. Extend the [idle test](tests/gnome/idle.py). |
| Lumen lists power commands unconditionally and closes once the helper starts. A session denial can be invisible. This is a code inspection finding. | Share availability with the [power menu](../packages/a5os-desktop/usr/share/gnome-shell/extensions/power@a5os/extension.js). Add Suspend where available and Switch User only where supported. Test a rejected request and a policy change with the menu open. |

## Original first-screen proposal

The first prototype used a grid and a footer. The current menu keeps the
same functions in list rows and submenus following user feedback.

1. **Search** stays focused. Offer visible ways to choose Apps, Windows and
   Files, with `@` and `/` as hints. On a miss offer a deliberate search
   in Files or Software. Keep filenames out of ordinary results by default.
2. **Favorites and All Apps** occupy the center. Read the existing
   [dock favorites](crates/dock/src/model.rs) in order, preserving unavailable
   and redirected IDs. Offer Pin and Unpin without dragging. With no favorites
   show the alphabetical list immediately. Add letter navigation to the list
   and compare it with the [proposed grid](PLAN.md) using long app names.
3. **Places** opens Home, Downloads, Documents and Pictures using each
   account’s configured directories. Hide unavailable folders. Start with
   explicit destinations. Gate optional recent files and frequent apps behind
   the existing [privacy preferences](../apps/settings/src/system.rs).
4. **Settings, user account and Power** stay visible at the bottom, with
   power actions one deliberate choice away. Group Install, Remove and Update
   under Software. Put Capture, toggles, appearance and diagnostics under
   Tools. Keep every individual command searchable from Home.

Preserve a predictable initial selection and Escape path. Never make a power
action the default on opening Start. Prototype this layout on a narrow display
as well as a large one before adding sections or making the panel taller.

## Delivery and verification

- **First** fix the startup and clipboard routing defects. Assert which
  application, window or action actually ran. A screenshot alone cannot
  detect a wrong launch.
- **Next** prototype the first screen and accessible action menu. Try opening
  a pinned app, finding an unfamiliar app by browsing, opening Downloads,
  changing a touchpad setting and restarting with both keyboard and pointer.
  Record incorrect choices, steps, completion time and where people get stuck.
- **Then** tune ranking, file results and scrolling. In a release-build probe
  on an i7-14700 with GTK 4.24.1, Xvfb at 1× and Cairo, 1,000 matching entries
  cost about 59 ms median and 91 ms p95 of GTK main-thread CPU after the first
  Page Down. The next Page Down used 24 ms and 42 ms. These are 180 ms CPU
  sampling windows over 50 warm trials on a shared machine after two warmups.
  [First scroll](crates/launcher/src/ui.rs) materializes all remaining rows.
  Try bounded batches and measure actual Wayland paint time, cold starts and
  selection stability against the [existing baseline](../docs/performance.md#lumen-search-and-startup).

The packaged GNOME session passed the Start, dock and window-switching
checks. The standalone selector test twice timed out on its first launch
during concurrent builds, then passed all 13 typing delays on a lighter run.
In the failed runs, GNOME reported 742 ms and 919 ms between the observer’s
ready signal and the overview closing. The test waits 600 ms after Escape.
Synchronize on the overview closing before measuring key input.
Check the Down and Tab cases separately, since ordinary typing can succeed
while a navigation key is lost.

The probes do not establish physical display latency, touch behavior, screen
reader speech or usability with real people. Verify those, mixed-scale
monitors, input methods, actual login policy and shutdown with unsaved work
on disposable systems before release.


## Remaining hands-on validation

Use a disposable system for the power tasks. Give each participant a fresh
account with known favorites and an existing account with custom folders.
Alternate list and grid order. Have them open a favorite, find an unfamiliar
app, open Downloads, adjust touchpad settings and choose Restart. Repeat with
pointer and keyboard. Record the first control tried, wrong launches, number
of actions, elapsed time to the intended destination and any outside help.
Repeat with a real touchscreen, spoken output, mixed-scale monitors and the
participant’s input method. Record consent before collecting feedback.
For power, include an unsaved document that blocks the request and verify
that cancellation leaves the work intact. Automated fixtures can check the
selected destination and session messages but cannot measure discoverability.
