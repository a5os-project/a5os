# 1. Desktop actions

Status: **implemented** under the [shared contracts](README.md). Items marked
**assumption** still need a test. The [broker's README](../../../desktop/broker/README.md)
lists the checks.

## What a person gets

You turn on desktop actions for a coding agent and ask it to find last month's
invoice and point out the budget spreadsheet.

1. The first search asks: *Let “claude” search file names in your home folder?*
   It says that names can reach the agent's model provider and that A5OS cannot
   verify the program's name. Cancel has focus.
2. After Allow, later searches run without asking. Window titles are a separate
   permission and ask once more, and so is marking a window. The spreadsheet then
   asks for your attention. It never comes to the front by itself.
3. A change, such as moving the dock, asks every time with the old and new
   values. You can undo it afterwards.
4. Settings lists each agent's permissions and revokes them. Locking the screen
   or turning off the agents extension stops every agent action.

Nothing is on by default, and nothing runs until an agent asks.

## What exists

| Today | Consequence |
| --- | --- |
| Lumen's private [`Action` enum](https://github.com/a5os-project/lumen/blob/main/crates/launcher/src/actions.rs) includes power and terminal text | Agents get a separate, smaller catalog |
| Lumen shares the [panel table](https://github.com/a5os-project/a5os-apps/blob/main/actions/src/panels.rs) through `a5os-actions`. Settings opens Appearance for an [unknown route](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/activation.rs) | The broker rejects unknown panels |
| Harbor's [search provider](https://github.com/a5os-project/harbor/blob/main/src/desktop.rs) has one active search for all callers, and matches **contents** if the user enables that | An agent could cancel the person's Lumen search, or probe contents with a file name permission |
| Lumen's [window bridge](https://github.com/a5os-project/lumen/blob/main/extension/extension.js) serves only the focused Lumen window. GNOME's `Introspect` serves only two portal backends | Agents need another bridge |
| [`agent-start`](../../../packages/a5os-desktop/usr/bin/a5os-agent) runs workspaces under `dbus-run-session` | A plain D-Bus service file would start a second broker on the private bus |
| [`agent-mcp`](../../../desktop/agent/src/main.rs) blocks while a tool runs | It cannot see a cancellation, so the new server needs its own loop |

## Components

| Path | Contents |
| --- | --- |
| `apps/actions` | Library `a5os-actions`: panel table, catalog, types, validation and descriptions. Depends on `serde` and `serde_json` only |
| `desktop/broker` | `/usr/lib/a5os/actions` and `/usr/lib/a5os/agent-actions`. Adds `gio`, `libc` and two `futures` crates, no GTK. Separate because Cargo dependencies apply to a whole package, including the library Lumen uses |
| `agents@a5os/desktop.js` | Shell bridge to windows and Settings |

Settings and Lumen use the same `a5os-actions` library. Settings builds in
the apps workspace and Lumen pins that Git revision. The broker builds from
the desktop workspace against the verified apps export.

**Activation.** The D-Bus file has `Exec=/bin/false` and
`SystemdService=a5os-actions.service`, a user unit with `Type=dbus`. Tested on
a private `dbus-daemon`: activation fails at once, so a workspace cannot start
its own broker. The broker exits after 30 seconds without a call. It never starts
applications itself, because systemd would stop them with the unit. Shell does that
through the bridge below.

`agent-actions` uses `$A5OS_ACTIONS_SOCKET` if set, `$XDG_RUNTIME_DIR/bus` in
an unsandboxed workspace, and the session bus otherwise.

## Catalog

| Action | Tier | Grant scope | Arguments | Deadline | Release |
| --- | --- | --- | --- | --- | --- |
| `files.search` | read | `files.names` | `query`, `limit` 1–24, default 10 | 3 s | 1 |
| `windows.list` | read | `windows` | none | 2 s | 1 |
| `windows.attention` | navigate | `windows.attention` | `id` from `windows.list` | 2 s | 1 |
| `windows.focus` | navigate | only in a plan | a window number from Lumen's list | 8 s | 1 |
| `settings.open` | navigate | `settings.open` | `panel`, a canonical ID | 8 s | 1 |
| `settings.set` | change | always asks | `key`, `value` | 3 s | 2 |
| `files.reveal` | navigate | `files.reveal` | `uri` | 8 s | 3 |
| `apps.launch` | navigate | `apps.launch` | `app`, a visible desktop ID | 8 s | 3 |
| `files.open` | change | always asks | `uri` | 8 s | 3 |
| `documents.recognize_text` | read | `documents.text:FOLDER` | `uri`, `page` 1–9999, default 1 | 75 s | 3 |

**Who may use what.** An MCP client outside a sandbox gets no action of the
`change` tier, so neither `settings.set` nor `files.open`. The broker refuses
both with `denied` before asking anyone, and `agent-actions` does not list them.
A sandboxed workspace gets every action except `windows.focus`. Only a plan from
Lumen may switch windows. It gets all but `windows.attention`, `windows.list` and
`documents.recognize_text`, which it could not use.
`ActionId::allowed` in `apps/actions` is the only place with this rule.

`files.open` is a change because it hands a file the agent may have written to
an application outside the sandbox, such as the person's browser. It refuses
executables, scripts, desktop files and package installers. For agents it also
refuses web pages, SVG and other XML files, and everything that leads an app to an
address: playlists, torrents and text with the name of a sound or a video. The type is
checked by name and by content, so `invoice.pdf` with a page inside is a page.

**No agent gets a file that agents write.** For an agent, every action that takes a
file refuses `~/Agents/sandboxes`, also through links, and searches leave it out.
Otherwise a sandboxed agent could hand its own bytes to a program outside.

A new action always gets a new scope, so an upgrade cannot widen a permission
already given. `windows` once covered switching windows. A saved one now covers only the
list. Excluded actions have no entry and return `unknown-action`.

Arguments are one JSON object of at most 16 KiB. Unknown fields are refused.
Strings reject control characters. File URIs must be
local, inside the home folder after resolving symlinks, and have no hidden
component. The broker opens the file first and then checks which file it opened.
For `files.open` and text recognition, an error that tells whether a file exists
comes before the question only for a client that may see file names. Others hear
it after the person has answered.
Results are at most 64 KiB, window titles 200 characters and
recognized text 32 KiB. Anything cut is marked `truncated`.

## Broker interface

`org.a5os.Actions` at `/org/a5os/Actions`:

```xml
<node><interface name="org.a5os.Actions">
  <method name="Call"><arg name="request" type="s"/><arg name="client" type="s"/><arg name="action" type="s"/>
    <arg name="arguments" type="s"/><arg name="result" type="s" direction="out"/></method>
  <method name="Describe"><arg name="plan" type="s"/><arg name="steps" type="s" direction="out"/></method>
  <method name="RunReviewed"><arg name="request" type="s"/><arg name="plan" type="s"/>
    <arg name="results" type="s" direction="out"/></method>
  <method name="Cancel"><arg name="request" type="s"/></method>
  <method name="ListGrants"><arg name="grants" type="a(sssx)" direction="out"/></method>
  <method name="Revoke"><arg name="grant" type="s"/></method>
  <method name="RevokeAll"><arg name="client" type="s"/></method>
  <method name="ListChanges"><arg name="changes" type="a(sssxs)" direction="out"/></method>
  <method name="Undo"><arg name="change" type="s"/></method>
  <signal name="GrantsChanged"/>
  <signal name="ChangesChanged"/>
  <signal name="Progress"><arg name="request" type="s"/><arg name="step" type="u"/><arg name="state" type="s"/></signal>
</interface></node>
```

- `request` is the caller's own ID, `[A-Za-z0-9_-]{1,64}`. `Cancel` works only
  on requests from the same connection.
- `client` is `label:NAME` or `workspace:NAME`, with names of at most 40
  letters, digits, spaces, dots, hyphens and underscores.
- Arguments and results are JSON, so D-Bus and MCP share one validator.
- A plan is `[{"action": …, "arguments": {…}}]` with 1–4 steps. `Describe`
  returns each step's title, detail, tier, optional warning and, for `files.open` and
  `files.reveal`, an opaque `file` without running it. `RunReviewed` takes the same steps,
  each with the `file` from the description that the person saw. It stops at the first failure and reports steps as `done`,
  `failed` or `skipped`. It sends `Progress` to its caller only, with steps
  counted from 0 and the states `running`, `done`, `failed` and `skipped`. For a
  `Call`, step 0 is `waiting` while a question is open. `Cancel` skips
  steps that have not started. Finished steps are not rolled back.
- Grant rows are ID, client, scope and time. Change rows are ID, client,
  summary, time and the reason it cannot be undone, empty if it can. The client is
  `person` for a plan from Lumen. `RevokeAll` takes one client, or an empty string for every
  client. No method adds a grant.
- The journal never contains arguments.
- Methods are only added. An open MCP client can outlive a package upgrade.

| Error `org.a5os.Actions.Error.*` | MCP code | Meaning |
| --- | --- | --- |
| `InvalidArguments`, `UnknownAction` | `invalid-arguments`, `unknown-action` | Names the field, never echoes a long value |
| `Denied` | `denied` | The person said no, a recent refusal still applies, or this caller may never do this |
| `NoApproval` | `no-approval` | The prompt expired or could not be shown |
| `Unavailable` | `unavailable` | Locked, extension off, or Harbor or a schema missing |
| `NotFound` | `not-found` | Window closed, file moved or changed since its review, or undo no longer applies |
| `Busy` | `busy` | Too many calls |
| `TimedOut`, `Cancelled` | `timed-out`, `cancelled` | Deadline passed, or the caller cancelled or left |

## MCP server

`agent-actions [--client ID]` accepts the protocol versions `agent-mcp` does.
A reader thread feeds the GLib loop, so `notifications/cancelled` reaches a
running call. Lines are limited to 1 MiB. Listing tools never starts the
broker. With a progress token, it reports once that it is waiting for approval.
Errors are `{"error": code, "message": …}` with `isError`.

```json
[{"name": "files_search", "description": "Search file and folder names in the user's home folder. Does not read contents.",
  "inputSchema": {"type": "object", "additionalProperties": false, "required": ["query"], "properties": {
    "query": {"type": "string", "minLength": 2, "maxLength": 256}, "limit": {"type": "integer", "minimum": 1, "maximum": 24}}}},
 {"name": "windows_list", "description": "List open windows on the user's desktop, most recently used first.",
  "inputSchema": {"type": "object", "additionalProperties": false, "properties": {}}},
 {"name": "windows_attention", "description": "Ask the user to look at a window, using an id from windows_list. …",
  "inputSchema": {"type": "object", "additionalProperties": false, "required": ["id"], "properties": {
    "id": {"type": "string", "maxLength": 40}}}},
 {"name": "settings_open", "description": "Open a page of A5OS Settings. Changes nothing. The window never takes the keyboard. …",
  "inputSchema": {"type": "object", "additionalProperties": false, "required": ["panel"], "properties": {
    "panel": {"type": "string", "enum": ["appearance", "dock", "…"]}}}}]
```

The full `panel` list is generated from the panel table. Results are
`structuredContent` plus the same JSON as text, for example:

```json
{"matches": [{"uri": "file:///…", "name": "…", "folder": "~/Documents", "kind": "file", "type": "application/pdf"}], "complete": true}
{"windows": [{"id": "k3f9-42", "app": "org.a5os.Editor.desktop", "app_name": "Editor", "title": "…", "workspace": 2, "focused": false, "minimized": false}], "truncated": false}
```

`agent-actions grants` and `agent-actions revoke ID|--all` work in a terminal.

## Windows, Settings and files

`agents@a5os` exports this at `/org/a5os/Agents/Desktop` on Shell's connection.
It also owns the prompt, so one switch turns off approval and access together.

```xml
<interface name="org.a5os.Agents.Desktop">
  <method name="Ready"><arg name="ready" type="b" direction="out"/></method>
  <method name="ListWindows"><arg name="windows" type="a(ssssubb)" direction="out"/></method>
  <method name="ActivateWindow"><arg name="id" type="s"/><arg name="activated" type="b" direction="out"/></method>
  <method name="MarkWindow"><arg name="id" type="s"/><arg name="marked" type="b" direction="out"/></method>
  <method name="OpenSettings"><arg name="panel" type="s"/><arg name="focus" type="b"/>
    <arg name="opened" type="b" direction="out"/></method>
  <method name="LaunchApp"><arg name="app" type="s"/><arg name="focus" type="b"/>
    <arg name="launched" type="b" direction="out"/></method>
  <method name="OpenFile"><arg name="uri" type="s"/><arg name="type" type="s"/><arg name="focus" type="b"/>
    <arg name="opened" type="b" direction="out"/></method>
  <method name="RevealFile"><arg name="uri" type="s"/><arg name="focus" type="b"/>
    <arg name="revealed" type="b" direction="out"/></method>
</interface>
```

- **Authentication.** Each method asks the bus who owns `org.a5os.Actions` and
  accepts only that sender, like the [prompt](presence.md#confirmation-dialog).
  GNOME's own `DBusSenderChecker` does not fit, because its `destroy` in GNOME 51
  never releases its watches and Shell rebuilds this object at every unlock. An unsandboxed program could claim the name before
  the broker starts, but it already has the session bus. This is not a boundary.
- **Ready** is true only in an unlocked user session. The broker checks it
  before every agent action, including file search.
- **Windows** follow Lumen's exclusions, at most 64. An ID joins a random token
  from Shell's startup with the stable sequence, so an old ID fails after a
  new login but survives the lock screen. The window is looked up again and no other is ever picked.
- **Focus.** `focus` is true only for a step in a reviewed plan. For an agent it is always
  false, also right after **Allow**. The keyboard then [stays where it is](#an-agent-never-takes-the-keyboard).
- **Reviewed plans** carry the bare window number from Lumen's own list, which
  was taken in this session moments earlier. `ActivateWindow` accepts nothing else, and
  `MarkWindow` accepts only the full ID that agents have.
- **Settings** starts `/usr/bin/a5os-settings PANEL` and respects
  `allowSettings`, like [Control Center](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/controls@a5os/extension.js).
  It also passes an activation token with Mutter's current time. In a test, a
  Settings window that was already open stayed behind without one.
- **Launching.** `LaunchApp` acts like a click in the dock on a visible desktop ID. For an agent,
  an app that is open is only marked and does not hear of the request.
  `OpenFile` starts the default app for the type the broker checked, so a file
  that changes afterwards cannot choose another app. Both use Shell's launch
  context. `RevealFile` calls Harbor's existing `FileManager1`.

### An agent never takes the keyboard

A window that comes to the front in a pause can catch the password that someone is about to
type. Waiting for a pause made that worse, so the broker no longer does it.
[`desktop.js`](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/desktop.js)
uses GNOME's own way to ask for someone: a notification, and a mark in the dock.

| How a window could get the keyboard | What prevents it |
| --- | --- |
| Shell or Mutter raises it for the launch | The launch carries a time before the last input, so Mutter marks the window |
| A new window that says nothing about its launch, as most do | It opens below the current window |
| The app raises itself. X11 apps can, and so can the app in use | The focus goes back in the same call, before any key can arrive |

This holds for the agent's app for two minutes after the request, because it may start slowly. Until
that app has shown a window, but for 30 seconds at most, it also holds for every other new window, because
some apps do not name theirs. A dialog of the current window is exempt, and so is anything after the person
has used Start or the overview. Going to a window, by any means, ends the rule for its app. In doubt the
window waits below and asks for attention. Shell turns the extension off while the screen is locked, and this
rule stays, so an app that an agent opened just before does not have the keyboard after unlocking.

**File search.** Harbor gains `io.github.andershfranzen.Harbor.FileNames` with
`Find(s query, u limit) → (a(ssssx) matches, b complete)`: URI, name, kind,
content type and modification time. It reuses the existing walk with contents and hidden files off,
and every call stands alone, so callers cannot cancel each other or read each
other's results. At most eight run at once. The kind is `file`, `folder` or `link`. `complete` is false if the existing 450 ms
limit ends the walk. There is no fallback to the search provider. [Ask](ask.md)
calls this method from Lumen directly. Those results go to the person, so no
grant is involved.

**Text recognition.** `/usr/lib/a5os/recognize` is a second binary of Preview and prints one
page's text. The broker passes an open descriptor, so the file cannot be swapped after the
check. A page without text returns an empty string. A grant covers one folder without subfolders.

Anyone can have written the file, so each decoder runs in
[a sandbox of its own](https://github.com/a5os-project/a5os-apps/blob/main/preview/src/sandbox.rs), for Preview's windows as well. It has the
read-only system, the open file as `/input` and its output. It has no home, network, session bus, `/proc`
or place to write, and it cannot start another program or open a socket. It gets 1.5 GiB, 16 threads and
30 seconds. The [unit](../../../desktop/broker/data/a5os-actions.service) limits all requests together to 3 GiB.
If Bubblewrap cannot start, nothing is decoded.

**The file that was reviewed.** `Describe` and the question for an agent name one exact file. Its identity is the real
path together with the device, inode, size and change time, which no program can set back. For a folder,
only the folder itself counts. The broker compares all of that and the type again when it opens the file, and otherwise answers
“This file changed after you reviewed it. Ask again.”

That is not enough for a file that a sandboxed agent can still change. A program that has mapped a file into its
memory writes to it without a new change time, for a moment on a disk and for good on tmpfs. For such a file, the
identity also holds the SHA-256 of its content. At the end the broker copies it to a private folder in
`~/.cache/a5os/opened`, compares the copy, and gives the app the copy, which is read-only. The review and the dialog say so.
Copies go after a day. A file over 256 MiB is refused, because copying it could take too long.

[`copies.rs`](../../../desktop/broker/src/copies.rs) decides which files those are: everything below `~/Agents/sandboxes`
and the `write` folders of every policy there. While any workspace exists, also a file with a second name, and one that some
program has open or mapped for writing, because the person may have moved it out of a shared folder. The kernel tells
that by refusing a read lease. A policy that cannot be read counts as sharing everything. All other files
open as they are.

## Callers and grants

| Caller | How the broker knows | Grant lifetime |
| --- | --- | --- |
| Unsandboxed client | It says so. `--client` from registration wins over MCP `clientInfo`. Shown as *a program calling itself “claude”* | Until revoked |
| Sandboxed workspace | Its own socket | Until the workspace stops |
| Lumen | Shell confirms the sender is the focused Lumen window | None, one reviewed plan |

**Workspace.** The [sandbox](sandbox.md) supervisor listens on a socket that only
that workspace can see. For each connection it starts `agent-actions --workspace
NAME` in the workspace's unit, outside the sandbox, with the connection as
standard input and output. Inside, `agent-actions` finds the socket through
`A5OS_ACTIONS_SOCKET` and only copies bytes. The MCP server therefore runs where
the agent cannot change its name. The broker checks that its caller belongs to
`a5os-agent-NAME.service`, that the unit was started with `--sandbox`, and ties
grants to the unit's invocation ID. An unsandboxed program can still forge this,
like any other claim it makes.

**Lumen.** The broker calls a new `IsFocused(s sender) → b` on
`io.github.lumen.Windows`, built from `_focusedCaller`. It checks once, when the
plan arrives, because the first step may move focus.

**Storage.** `$XDG_STATE_HOME/a5os/actions/grants.json`, mode 0600, replaced
atomically, holds `{"version": 1, "grants": [{"id", "client", "scope",
"created"}]}`. Workspace grants and undo records live in
`$XDG_RUNTIME_DIR/a5os/actions`, as `workspaces.json` and `changes.json`. An unreadable or newer file means no grants and
is left alone, so the client is asked every time until someone moves it away.
Revoking also cancels that client's running calls in the scope.

**Prompt.** The broker calls `org.a5os.Agents.Prompt`.
[Design 3](presence.md#confirmation-dialog) owns that interface, the queue,
expiry and repeated refusals. The broker sends the exact arguments as detail
lines and refuses a request that exceeds the dialog's limits. It uses a call
timeout of 300 seconds and withdraws the prompt when its caller cancels or
leaves. `blocked` means that the person blocked the workspace. All of its permissions and calls end,
and the client hears of an ordinary refusal. The dialog refuses what it asks later. Several first calls from one client share one question. Time spent waiting for a person does not count toward an action's
deadline.

**Timeouts.** The usual D-Bus limit of 25 seconds is shorter than a person. Callers
set 330 seconds for `Call` and 45 for `RunReviewed`, and send `Cancel` when their own
limit passes. The broker checks for cancellation again after an Allow and before it
acts, so a late click cannot run something already reported as failed.

## `settings.set`

| Key | Values | Backing |
| --- | --- | --- |
| `appearance.style` | `light`, `dark`, `system` | `org.gnome.desktop.interface color-scheme` |
| `appearance.accent` | Ten [accent names](https://github.com/a5os-project/a5os-ui/blob/main/accent/src/palette.rs) | `… accent-color` |
| `appearance.animations`, `clock.seconds`, `clock.weekday`, `battery.percentage` | Boolean | `… enable-animations`, `clock-show-seconds`, `clock-show-weekday`, `show-battery-percentage` |
| `text.size` | 75–200 % | `… text-scaling-factor` |
| `dock.position` | `left`, `right`, `top`, `bottom` | `org.a5os.dock dock-position` |
| `dock.icon_size`, `dock.opacity` | 16–44, 0–100 % | `… dash-max-icon-size`, `background-opacity` |
| `dock.hide` | `never`, `smart`, `always` | `… dock-fixed`, `autohide`, `intellihide` in one delayed write, like [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/desktop.rs) |
| `windows.gaps`, `windows.gap_size` | Boolean, 0–48 | `org.a5os.tiling gaps-enabled`, `gap-size` |
| `windows.center_new` | Boolean | `org.gnome.mutter center-new-windows` |
| `notifications.banners` | Boolean | `org.gnome.desktop.notifications show-banners` |
| `accessibility.high_contrast`, `accessibility.reduce_motion` | Boolean | `org.gnome.desktop.a11y.interface high-contrast`, and `reduced-motion` as `reduce` or `no-preference` |
| `touchpad.natural_scroll`, `mouse.natural_scroll` | Boolean | `org.gnome.desktop.peripherals.touchpad` and `.mouse natural-scroll` |
| `bluetooth.enabled` | Boolean | BlueZ `org.bluez.Adapter1` property `Powered` on the default adapter, like [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/connections.rs) |
| `sound.volume`, `sound.muted` | 0–100 %, Boolean | `wpctl` on the default output, like [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/hardware/sound.rs) |

The range for text size is narrower than in Settings, so Undo stays on screen.
Turning Bluetooth off carries a warning that names any connected keyboard or
mouse. Screen lock, privacy, screen reader, shortcuts, extensions, default apps,
displays, networks, accounts and updates are left out. So is the workspace
count, because undo cannot put moved windows back.

**Undo.** If a change could not be recorded, nothing changes. The broker checks that the keys are writable, stores each key's *user*
value or that it had none, writes, syncs and reads back. Undo restores the value
or resets the key. It works only while the value is still the one the agent set,
so it never overwrites a newer choice. Volume also needs the same output device.
Bluetooth compares the adapter address too. The last 20 changes are kept until
logout and shown in [Settings → AI](setup.md#permissions). MCP does not offer
undo.

## Failure, privacy and security

- Cancelling dismisses the prompt and runs nothing. Disconnecting cancels all
  of a client's calls. A setting write that has started finishes and stays in
  the undo list.
- A client may run four calls and the broker sixteen. More return `busy`.
- If the broker crashes, calls fail and are not retried. If Shell restarts or
  the screen locks, waiting prompts count as no.
- Outside a sandbox, any program running as the user can edit the grants file
  or call GSettings. User-facing text must not claim protection from that.
- Granted names, titles and text can reach a model provider. Titles can include
  private browsing pages. Results may contain instructions aimed at the agent.
  They never change a grant, but A5OS cannot make a client ignore them.

## Tests

| Check | Harness |
| --- | --- |
| Validation, descriptions, who may use what and a golden `tools/list` | `cargo test -p a5os-actions`, in `make quick` |
| Grants, corrupt files, refusals, a blocked workspace, limits, cancel, disconnect, links, agents' own files, file types, files that change during a review, undo after a newer edit, idle exit | [`desktop/broker/tests/session.sh`](../../../desktop/broker/tests/session.sh), with the real broker and fake Shell, Harbor, BlueZ, `wpctl` and systemd on a bus that cannot start services |
| MCP handshake, cancel during a prompt, workspace identity, the socket out of a sandbox | `mcp.py` in the same script |
| Other callers refused, stale IDs, attention, lock, extension off, focus for plans | [`tests/agents/desktop.sh bridge`](../../../tests/agents/desktop.sh), in private headless Shell with the built Settings |
| Real keys while an agent uses every action, through the real broker. All text must arrive in the person's window | [`tests/agents/desktop.sh typing`](../../../tests/agents/desktop.sh) |
| What a decoder can reach, and no decoding without a sandbox | `cargo test -p a5os-preview`, and `files.py` in the script above |
| `IsFocused` refuses an unrelated client | [Lumen's policy test](https://github.com/a5os-project/lumen/blob/main/tests/gnome/policy.py) |
| Agent and user searches at once, contents never matched | Harbor unit test, [`integration.sh`](https://github.com/a5os-project/harbor/blob/main/tests/integration.sh) and [`harbor-default.sh`](../../../tests/harbor-default.sh) |
| Installed files and removal | [`check.sh`](../../../tests/check.sh), [`agent-defaults.sh`](../../../tests/agent-defaults.sh) |

## Packaging and upgrades

`a5os-apps` ships both binaries, `recognize`, the D-Bus file and the unit, and depends on
Bubblewrap. The
[builder](../../../packages/a5os-apps/build-deb) lists binaries by name for dependency
scanning, so add both there. `a5os-desktop` ships the extension and an
`agent-actions` link to the dispatcher. No new Debian package is needed. If
Lumen, Harbor and the broker differ in version, a missing method is
`unavailable`. Maintainer scripts never register clients or touch grants, and
removal leaves personal state in place.

## Delivery

Each step is one pull request. The first release is steps 1–5: `files.search`,
`windows.attention` with `windows.list`, and `settings.open`.

1. `a5os-actions` with the panel table, four actions and golden tests. Lumen and
   Settings use it. No visible change.
2. `FileNames` in Harbor, in the repository that owns it.
3. Broker, unit, grants and `files.search` against a fake bridge.
4. `desktop.js` in `agents@a5os`. Needs the prompt from [Design 3](presence.md).
5. `agent-actions`, dispatcher link and guide.
6. `Describe`, `RunReviewed` and `Progress` for [Ask](ask.md).
7. `--workspace`, with [sandboxed workspaces](sandbox.md).
8. `settings.set` with undo. Only sandboxed workspaces and Lumen get it.
9. Separately: `files.reveal`, `apps.launch`, `files.open`, text recognition.

## Open questions

| Question | Recommendation |
| --- | --- |
| Remember grants for programs that name themselves? | Yes. Asking every time teaches people to click Allow, and the sandbox is the real protection |
| Let granted searches continue while locked? | No. Revisit if long sandboxed jobs need it |
| Does an open Settings window reliably take focus in a plan? | Only with a launch token, which `OpenSettings` now passes. Control Center launches it without one |
| Does the file manager take focus after `files.reveal` in a plan? | A new window does. One that is open is marked, because Harbor gets no token |
| Do clients accept these schemas and `structuredContent`? | **Assumption**. Schemas avoid `oneOf` and the text block repeats the result. Check each client in [Setup](setup.md) |

## Contract changes

Both are now part of the [shared contracts](README.md#shared-contracts).

1. **Workspace grants end when the workspace stops**, not only when revoked.
   Names can be reused, and another project would inherit the permission.
2. **`agents@a5os` also exports the desktop bridge.** Lumen's bridge must keep
   refusing other callers, and a second extension could stay on while the prompt
   is off. This design owns `desktop.js`, Design 3 the rest.
