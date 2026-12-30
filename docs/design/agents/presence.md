# Agents in the top bar

Design 3 of [Agents on the A5OS desktop](README.md). Status: **implemented**, except for the parts that
other designs own. It covers the Shell extension `agents@a5os` and the `agent-state` command.

## What the user sees

An icon appears beside the tray while an agent workspace is running or a coding client has reported
its state. It is hidden the rest of the time. A number shows how many agents need an answer.

```text
 A5  1 2 3 4 5         Tue 29 Dec  20:14        (◈ 1)  [tray]  [status]
              ┌──────────────────────────────────────────────┐
              │ ui-tests                     Waiting for you │
              │ “Which database should I use?”               │
              │    View                                      │
              │    Take Control                              │
              │    Open Terminal                             │
              │    Stop…                                     │
              │ index-tests                 Working · 12 min │
              │ Temporary desktop                    Running │
              │ Codex in site                   Done · 3 min │
              └──────────────────────────────────────────────┘
```

| Row | Actions |
| --- | --- |
| Desktop workspace | View, Take Control, Open Terminal, Stop… |
| Terminal workspace | Open Terminal, Stop… |
| Temporary MCP desktop | View, Take Control, Stop… |
| Client in an ordinary terminal | Show Terminal. A5OS cannot tell what ending it would lose, so there is no Stop |

Rows open to show their actions and what the agent can reach: **Sandboxed** or **Full access to your
files**. Rows for clients in an ordinary terminal always say the latter. A sandboxed row adds
[what its policy allows](#what-a-sandbox-can-reach). Waiting comes first, then working, running and done. A row shows
**Running** until something reports a state. The menu never guesses from CPU use or terminal text.

Below 440 logical pixels, where
[Control Center](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/controls@a5os/extension.js)
also turns compact, the number disappears and the menu is 300 px wide. Names are ellipsized and
messages wrap to two lines. The list scrolls and stops at 20 rows with “N more in agent-list”.
A tray keeps its place next to the status menu, so this icon sits on its other side.
Rows keep their order while the menu is open, so a change never moves a different row under the pointer.
Above them, “Requests paused” and “Requests blocked” list who cannot ask at the moment, with **Resume** or
**Unblock** for each. A name that a client claims for itself is in quotation marks there.
Waiting has its own icon shape as well as the accent color. The accessible name is a sentence such
as “Agents, 1 waiting, 3 running”.

### What a sandbox can reach

| Policy | Line in the row |
| --- | --- |
| `network.mode` | No network, Reaches allowed hosts only, or Reaches the internet, your local network and VPNs |
| `network.local` | Reaches a service on this computer |
| `write` | Can change files in 2 shared folders |
| `read` | Can read a shared folder |
| `actions` | Can ask to use your desktop |
| Missing, unreadable, damaged or newer | Its access is unknown |

The menu reads `~/Agents/sandboxes/NAME/policy.json` in the background each time it opens. The row says
“unknown” until the answer arrives. As in the [sandbox](sandbox.md) itself, another version or an unknown field
makes the whole file unknown, so [`reach.js`](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/reach.js)
needs an update with every new field in [`policy.rs`](../../../desktop/sandbox/src/policy.rs).

An agent inside can influence neither the path nor the text. The name comes from systemd's unit and has only
letters, digits, hyphens and underscores. The file lies beside the folders that the sandbox mounts, and
nobody can share a folder in `~/Agents`. The row shows fixed words and numbers, never a host or a folder name.
The file can be ahead of a running workspace: `agent-sandbox grant` works from the next start, and the row
lists that folder at once.

## What exists

- The [dispatcher](../../../packages/a5os-desktop/usr/bin/a5os-agent) runs each workspace as the
  transient unit `a5os-agent-NAME.service` in `a5osagents.slice`, with its own tmux socket, D-Bus
  session and runtime directory. `agent-view`, `agent-attach` and `agent-stop` already do the work
  behind most menu actions. Nothing reports agent state.
- [Power](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/power@a5os/extension.js)
  uses `ModalDialog` with focus on Cancel.
  [Keep Awake](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/controls@a5os/awake.js)
  opens a private bus connection whose closing releases everything it held.
- The [session generator](../../../desktop/session/src/main.rs) enables components, and
  [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/desktop/shell.rs) turns them off per account.

## Workspace events

The systemd user manager is the only source of truth. The extension keeps no state file and starts
no helper. On enable it opens a private session bus connection and works in this order:

1. Match `UnitNew`, `UnitRemoved` and `Reloading` on `org.freedesktop.systemd1.Manager`, and watch
   the owner of `org.freedesktop.systemd1`.
2. Call `Subscribe()`. Without a subscriber, systemd sends neither those signals nor
   `PropertiesChanged`. A second call on one connection returns `AlreadySubscribed`, so a private
   connection avoids clashes with other extensions. Closing it ends the subscription.
3. Call `ListUnitsByPatterns([], ['a5os-agent-*.service', 'a5os-client-*.service'])`. A
   `UnitRemoved` that arrives before the reply wins over the reply.
4. For each unit, match `PropertiesChanged` on its object path. While it runs, `Get` `ActiveState`,
   `ActiveEnterTimestamp`, `StatusText` and `ExecStart` once. The listing already contains the
   description. `GetAll` would also return the environment.

`UnitNew` only means that systemd loaded a name, so a row also needs an `ActiveState` of
`activating`, `active` or `deactivating`. It must never lead straight to a `Get`. Reading a property of
a unit that has just gone loads its name again, which sends another `UnitNew`. A probe that did this
received tens of thousands of signals within four seconds of one unit stopping. The extension calls
`ListUnitsByPatterns` with that one name instead, which never loads a unit, and reads only units that
run. In `ExecStart`, the word after the workspace name is
`start`, `desktop` or `temporary` and selects the actions. `--sandbox` right after it marks a
[sandboxed workspace](sandbox.md), by the same rule that the action broker uses. This also covers workspaces started before an upgrade.

After `Reloading(false)` or a new manager owner, steps 2 to 4 run again. Login, Shell restart, unlock
and re-enabling use the same path. Shell disables `user` mode extensions while the screen is locked,
so nothing is connected or drawn there.

## Reporting state

```text
agent-state working|waiting|done [MESSAGE]
agent-state clear
agent-state STATE --client PID --name LABEL [MESSAGE]     outside a workspace
```

The dispatcher passes this command to a Rust helper, `/usr/lib/a5os/agent-state`.
[Setup](setup.md) decides which client hooks call it. The helper replaces control characters with
spaces, removes invisible direction characters, shortens the message to 120 characters and gives up
after two seconds. It exits with 0 after a report, 1 after a failure and 2 for wrong arguments. Hooks
ignore its failures.

**Inside a workspace**, the state is the unit's own `StatusText`, for example
`waiting 1798571110 Which database should I use?`. The number is Unix time in seconds, and an empty text
means no state. Hooks repeat `working` after every step, so a repeated state keeps the time of its first
report. The helper finds out from its own cgroup which workspace it runs in, reads the old text, then runs `systemd-notify --status=…` with
`NOTIFY_SOCKET=$XDG_RUNTIME_DIR/systemd/notify`. That command waits until the manager has read the
message, which a short-lived sender needs for correct attribution. No new storage is involved:

- systemd finds the unit from the sender's cgroup, so one workspace cannot overwrite another's state
  by mistake or by claiming its name. It also rejects invalid UTF-8 and overlong text.
- `StatusText` emits `PropertiesChanged`, survives a Shell restart and disappears with the unit.

The dispatcher adds `-p NotifyAccess=all` when starting a workspace. It must also
`unset NOTIFY_SOCKET` in its `server` branch. Otherwise a development server with systemd support
could send `STOPPING=1` from inside a workspace and begin its shutdown.

**Inside a sandbox** no systemd socket is available. The helper hands the word and message to the
sandbox supervisor through `/run/a5os/host`. The supervisor checks both and reports them for its own
unit, which keeps `NotifyAccess=main`. A hostile agent can change its label and nothing else.

`/run/a5os/host` is a Unix stream socket. If it exists, the helper uses it and nothing else. Each
connection carries one request and one reply, both a UTF-8 line that ends with a newline:

| Line | Format | Limit |
| --- | --- | --- |
| Request | `state WORD` or `state WORD MESSAGE` | 1024 bytes |
| Reply | `ok` or `error REASON` | 256 bytes |

`WORD` is `working`, `waiting`, `done` or `clear`, and `clear` has no message. `MESSAGE` has at most 120
characters and no control characters. The first word names the operation, so `browser` can share the
socket. The supervisor must check all of this again, because the agent can write to the socket directly.
It then sends its own `STATUS=WORD SECONDS MESSAGE`, or an empty `STATUS=` for `clear`. The time comes
from its own clock and stays the same while the word does. The helper gives up two seconds after it starts.

**Outside a workspace**, a report needs an owner whose exit removes it. `--client PID` names the
coding client, which must be an ancestor of the caller. A shell hook passes `"$PPID"`. Inside a workspace
or sandbox the option is ignored, so one hook command works everywhere. The user manager is refused as a
client, because it adopts orphans and would never exit. The first report starts
`a5os-client-PID.service`, a small process that waits on the client's pidfd and a private socket at
`$XDG_RUNTIME_DIR/a5os-client-PID/state`. Later reports go to that socket, in the same format as
`/run/a5os/host`. The holder checks that the sender descends from the client, updates its own
`StatusText` and exits with the client. To the extension it is one more unit. Its `Description` holds the
label and folder, such as “Codex in site”. At most 16 holders can exist. In a test the first report took
70 ms and later ones under 10 ms.

**Trust.** Any process of the user can join a cgroup or type into a workspace's tmux session, so
state is a hint. It never approves an action, grants access or hides a row. The extension parses the
text again, accepts only the three known words, limits the time to between unit start and now, and
shows the message as plain text in quotation marks below a name that A5OS supplies.

## Actions

View and Take Control run `/usr/bin/agent-view NAME [--control]`. Open Terminal runs
`/usr/bin/xdg-terminal-exec /usr/bin/agent-attach NAME`. Arguments are an array, never shell text.
Show Terminal walks up from the client's PID and activates the latest window owned by one of those
processes. A failed start shows “Could not open ui-tests”.

A person and an agent could otherwise both move the pointer in a controlled desktop. While
`agent-view --control` is open it holds an exclusive `flock` on the file `control` in the workspace's
runtime directory. Input commands in `agent-screen` take a shared lock and otherwise fail with “A
person is controlling this desktop. Wait and try again.” The pressing and typing tools in
[Design 5](perception.md) follow the same rule. Screenshots still work. A sandbox sees the file
read-only, which is enough for a shared lock. If an agent holds that lock for two seconds, the viewer
opens anyway, says so in its title and takes the lock as soon as it is free. A program that calls
`xdotool` directly is not blocked.

The dispatcher creates the file with mode 0600 when the workspace starts, in the `RUNTIME_DIRECTORY` of
its tmux server's global environment. `agent-screen NAME bus` prints the path. Older workspaces have no
file and no lock. An input command holds its lock from before the first event until after the last one, for
example with `flock --shared --nonblock`. The viewer closes by itself when the workspace ends.

**Stop** asks first, in the dialog described below:

| Workspace | Text |
| --- | --- |
| Named | **Stop “ui-tests”?** Its commands and apps end now. Unsaved changes in them are lost. Files already saved stay where they are. |
| Temporary | **Stop this temporary desktop?** Its apps end now. Unsaved changes and its app settings are lost. The client that opened it keeps running. |

The extension calls `StopUnit(unit, 'replace')`. The row reads **Stopping…** until `UnitRemoved`.
systemd sends SIGTERM and by default waits 90 seconds before killing. After ten seconds the row
offers **Force Stop**, which calls `KillUnit(unit, 'all', 9)`. The question closes if the unit
disappears, so an old click cannot stop a new workspace with the same name. Stop does not undo
changes or end programs that the agent started in other units.

## Notifications

| Event | Notification |
| --- | --- |
| State becomes `waiting` | “ui-tests is waiting for you”, the quoted message and the row's first action |
| State becomes `done` after at least 60 seconds of `working` | “ui-tests is done” |
| The unit's `Result` becomes `oom-kill` | “ui-tests ran out of memory and stopped” |

- Each row has at most one notification. Leaving the state or opening the menu removes it. Changes
  within 30 seconds update it without another banner. A client whose terminal has focus gets none. A
  terminal app that runs all its windows in one process counts as focused with any of them.
- `working` counts from the first report without another state in between.
- They use Shell's default policy and normal urgency, without sound. Do Not Disturb suppresses the
  banner and keeps the list entry. Full screen delays the banner.
- Locking disables the extension and removes its notifications, so messages never reach the lock
  screen. States found on login or unlock appear in the menu without a burst of banners.

## Confirmation dialog

The object is `/org/a5os/Agents/Prompt` on `org.gnome.Shell`, beside the
[desktop bridge](actions.md#windows-settings-and-files).

```xml
<interface name="org.a5os.Agents.Prompt">
  <method name="Confirm">
    <arg name="id" type="s" direction="in"/>
    <arg name="kind" type="s" direction="in"/>        <!-- once | grant -->
    <arg name="client" type="s" direction="in"/>      <!-- a label -->
    <arg name="workspace" type="s" direction="in"/>   <!-- verified sandbox, or empty -->
    <arg name="title" type="s" direction="in"/>
    <arg name="details" type="a(ss)" direction="in"/>
    <arg name="answer" type="s" direction="out"/>
  </method>
  <method name="Withdraw"><arg name="id" type="s" direction="in"/></method>
</interface>
```

The reply arrives when the person decides. `allowed` is the only yes. `denied`, `expired`, `locked`,
`busy`, `closed` and every D-Bus error mean no. The broker sets a call timeout of 300 seconds, since
the usual 25 is too short, and calls `Withdraw` when its client cancels or disconnects.

For each call the extension asks the bus who owns `org.a5os.Actions` and rejects any other sender with
`org.freedesktop.DBus.Error.AccessDenied`. It keeps watching that name while the request is open.
Another process of the same user could claim that name first, but a forged dialog returns its answer
only to the forger. The real broker acts on replies to its own calls.

```text
┌────────────────────────────────────────────────┐
│             Change the desktop style?          │
│   Asked by a client calling itself “codex”     │
│                                                │
│   From      Dark                               │
│   To        Light                              │
│                                                │
│   This allows the change once.                 │
│       [ Cancel ]              [ Allow ]        │
│                                                │
│             [ Block This Workspace ]           │
└────────────────────────────────────────────────┘
```

**Block This Workspace** appears only for a verified sandbox. The title and detail labels come from the
[action catalog](actions.md). A verified sandbox reads “Asked by the workspace “ui-tests””. For a `grant`, the last line becomes “This stays allowed until
you revoke it”, or “until this workspace stops” for a sandbox, followed by “Results may be sent to
the client's AI service.” Values are plain text
with control, direction and other invisible characters shown as escapes such as `\u{202e}`. The limit is
eight details of 500 characters, with labels of 60. A title has at most 200 characters, a client name 40
and an ID 64 letters, digits, hyphens and underscores. Longer requests fail with
`org.freedesktop.DBus.Error.InvalidArgs`, because a shortened argument is not the exact argument.

- **Focus.** Cancel has initial focus and Escape always cancels. Allow is never the default button.
  Shell gives the keyboard to a notification under the pointer, even now. The dialog takes it back and
  returns to Cancel.
- **Stray input.** Allow can always take focus, but ignores activation for 700 ms after the dialog
  opens, after the last key press and after Allow gets the focus. It does not matter how: Tab, an arrow
  key or a screen reader. Someone who completes a word in a terminal with Tab and Enter therefore does
  not approve anything. With the keyboard, press Tab, look, then press Enter. Enter and Space on
  Cancel follow the first two rules, so typing neither accepts nor dismisses a request. Escape never
  waits. Clicks and taps follow the same rules and must begin after the time ends. They do not move the
  focus, so one press is enough. An ignored press starts the 700 ms again, and so does each repeat of a
  held key. The time starts when the dialog is first drawn, and the time of the press itself counts, so
  input that Shell handles late after a stall is still early. Someone who types on without looking, and
  pauses for 700 ms both before Tab and after it, can still approve.
- **Exact text.** Long values wrap without the hyphens that Pango otherwise adds, and scroll while the
  buttons stay on screen. Up and Down scroll.
- **Queue.** One dialog shows at a time. Each workspace can have one request open. All other clients
  together can have three waiting, one per name. More get `busy`. Whoever had a dialog last goes last,
  so clients that fill their places cannot hold up a workspace. A request waits up to 60 seconds for earlier requests, an open menu, a drag, another system
  dialog or full screen to end, then returns `expired`.
- **Repeated requests.** The same request answers `denied` for ten minutes after a refusal, without a
  dialog. Outside a sandbox, another client name does not change that.
- **Pauses.** Every dialog that ends without Allow counts: refused, ignored or withdrawn. The first
  has no effect. The second pauses that client for 5 minutes, the third for 15 and each later one for
  60. The count fades only after an hour without such a dialog or a pause. Allow neither adds to it nor
  resets it. A paused client gets `denied` without a dialog. The menu shows “Requests paused” with
  Resume, which forgets refusals but keeps the count.
- **Block This Workspace.** The answer is `blocked`. The [broker](actions.md) then ends every permission
  that the workspace had and tells it only that the answer was no. Every later request gets `denied`, until
  the workspace stops or the person picks Unblock in the menu, which restores no permission. Asking again
  never ends it. A notification says where to undo it. The
  button sits apart, below the others, comes last in the Tab order and follows the rules for Allow.
- **Timeout.** 60 seconds without input, three minutes at most.
- **Lock and disable.** Locking answers `locked`. Disabling the extension answers `closed` and
  removes the object. The dialog also closes if the broker leaves the bus.
- **Screen reader.** The title names the dialog. Its description holds the requester, every detail
  and the last line. Focus then lands on Cancel.

### Who is paused

A verified workspace has its own count. Nothing that another workspace or client does can pause or block
it. It may have to wait for their dialogs, at most one from each other workspace and one from the clients
outside a sandbox. If that takes over a minute its request expires, which does not count, and it can ask
again. The unit's start time tells one run from the next, so a new workspace with an old name starts fresh.

Clients outside a sandbox choose their own name, so the dialog offers no block for them. It would only stop
clients that keep their name. The first two names with a count have their own, and all further names share
one. Two ordinary clients therefore do not pause each other, and a new name is not a new start. This is a
courtesy: such a program could claim another client's name to get it paused, or press Allow itself. To stop
one for good, end it or turn off its access in Settings.

Counts, pauses and blocks live in Shell's memory, so locking the screen keeps them. Signing out
forgets them.

### The worst case

| Who asks | Dialogs in any hour | If it never stops asking |
| --- | --- | --- |
| One workspace | 4 | 1 an hour |
| N workspaces together | 4 × N | N an hour |
| All clients outside a sandbox together, with changing names | 12 | 3 an hour |

Dialogs that the person allows come on top. Each Resume permits one more. An agent cannot start a workspace, so
the person decides N. An ignored dialog closes after one minute, or after three while the person uses the
pointer or keyboard. One workspace can therefore cover the screen for 4 minutes of an hour, at most 12.

These limits cover dialogs only. A workspace that keeps changing its reported state can still show a
notification banner every 30 seconds, also while it is blocked. Do Not Disturb hides them.

## Failures

| Failure | Result |
| --- | --- |
| No systemd user manager | No icon. The dialog still works |
| A manager call fails | Log once, keep the rows and list again on the next manager signal |
| The holder dies | Its row disappears. The next report starts a new one |
| The workspace predates the upgrade | View and Stop work. It shows Running until restarted |

## Privacy and security limits

- Nothing is written to disk or sent over the network. Messages exist in systemd's memory and in
  Shell. Hooks should send fixed words, not prompts.
- The dialog guards against mistakes. An unsandboxed process can press Allow by injecting input
  through `org.gnome.Mutter.RemoteDesktop`, the interface our own
  [test helper](https://github.com/a5os-project/lumen/blob/main/tests/gnome/keys.py) uses. Only the [sandbox](sandbox.md) closes that.
- An unsandboxed workspace can use `systemd/notify` to stop its own unit or extend its own stop
  timeout. Force Stop does not depend on that timeout.

## Cost

- **Idle:** one bus connection and four matches, three for the manager and one for its name. No timer, process or panel actor. Each user unit
  that starts or stops costs one name comparison. During parallel agent work on this machine that was
  51 signals in 45 seconds, sent because some other client had already subscribed.
- **Ten workspaces:** ten more matches and 40 small property reads at startup. Rows and elapsed times
  are built when the menu opens. Bursts of changes become one redraw.
- **Clients outside a workspace:** one sleeping process each.
- **Opening the menu:** one small file per sandboxed workspace.
- **Workspaces:** `serve` used to start `tmux has-session` and `sleep 1` every second, about 20 processes
  per second for ten workspaces. Now `tmux wait-for` sleeps until the server exits. For a temporary
  desktop, `agent-state wait PID` also sleeps on its owner's pidfd. Closing the first tmux session still
  ends the workspace. In a test an idle workspace started no process and did not wake these helpers.

## Tests

[`tests/agents/check.sh`](../../../tests/agents/README.md) follows the
[dictation](../../../tests/dictation/check.sh) and [power](../../../tests/power/session.sh) checks, with
private buses and headless Shell at 1280×720 and 360×640. It runs every file in `tests/agents/cases` in
its own session. A mock `org.freedesktop.systemd1` supplies units and stubs record commands. Captures go
to `dist/agents/`. It joins `make windows`, like the two scripts below.

- **Events and state:** one `Subscribe`, removal during listing, reload, manager restart, inactive
  names, unknown words, markup, future times, and no calls in ten idle seconds with ten workspaces.
- **Access:** every line, 13 damaged or newer policies, a hostile folder name, a file without permission
  and a pipe that never answers, while the menu still works.
- **Notifications:** Do Not Disturb, full screen, lock, the 30-second rule and a focused terminal.
- **Dialog:** key, pointer and touch input through Mutter's virtual devices, Enter held while it opens,
  an unmoved pointer, Tab and Enter while typing, queue, timeout, lock, disable, keyboard-only and touch approval, a wrong
  sender, a broker that exits, high contrast and large text. Full screen is simulated.
- **Pacing:** an hour of requests in 24 seconds, refused, ignored, withdrawn and under changing names, while
  another workspace still gets its turn. Growing pauses, the quiet hour, and a block through a lock and a restart.
- **Real parts:** the built broker, `desktop.js` and the dialog together: a grant, a refusal, a change
  from a sandbox, a file name with a direction character, a lock and a broker that dies.
- **Helper:** Cargo tests for parsing, ancestry and PID reuse. `tests/agents/state.py` uses disposable
  real units to check attribution, cleanup, `NOTIFY_SOCKET`, the sandbox client and the idle loop. It
  also runs the extension's unit model against the real manager.
- **Control lock:** `tests/agents/control.sh` opens the viewer on two private X displays.

Orca, a physical lock and a real coding client need a manual check.

## Packaging and upgrades

- `a5os-desktop` gains the extension and the `agent-state` link. `a5os-apps` gains the helper from a
  crate `desktop/agent-state`. There is no new package, dependency, schema or service file.
- Add `agents@a5os` to the session generator, the [session test](../../../tests/shell/session.py) and
  Settings as **Agents**, “Show running agents and confirm their requests”. The row must say that
  turning it off refuses those requests.
- Add the helper to the [apps builder](../../../packages/a5os-apps/build-deb), the `verify` list in
  [`dock.py`](../../../packages/a5os-desktop/usr/share/a5os/dock.py) and
  [`tests/check.sh`](../../../tests/check.sh). Update the installed guide and `AGENTS.md`.
- The extension appears at the next login. An existing `disabled-extensions` entry wins. Removal
  leaves nothing in the home folder.

## Delivery

One pull request each:

1. Extension with the live list, View and Open Terminal, plus the mock manager.
2. Dialog component, Stop and Force Stop.
3. `agent-state` inside workspaces, `NotifyAccess` and the unset socket.
4. Notifications.
5. The holder, clients outside workspaces and Show Terminal.
6. `org.a5os.Agents.Prompt` with a fixture broker. Actions that need approval depend on this.
7. Take Control with the control lock.
8. Event-driven `serve` loop.

## Open questions

| Question | Recommendation |
| --- | --- |
| Show which client opened a temporary desktop? | Yes, later. `agent-mcp` can pass its client's name as a label |
| Add Stop All? | Not at first. It makes one mistake expensive |
| Several agents in one workspace? | The last report wins. Use one workspace per agent |

## Contract changes

Trust rule 1 named only the session bus. It now also covers the accessibility bus in
`$XDG_RUNTIME_DIR/at-spi`, the login session's Wayland and X11 sockets, and every systemd socket. The
`private` socket in `$XDG_RUNTIME_DIR/systemd` can start units outside the sandbox.

## Checked assumptions

- Children of Shell inherit `DISPLAY` and `XAUTHORITY`, which `agent-view` requires. Checked in a headless
  session with Xwayland.
- `xdg-terminal-exec` passes the `agent-attach` command to Ghostty as separate arguments. Checked with
  `--print-cmd`, without opening a window.
- systemd 261 keeps the status text, reports it through `PropertiesChanged` and takes `%` in a
  description literally. Checked with disposable units.

Still open: whether Orca reads the dialog description before the focused button.
