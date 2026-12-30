# Trust boundaries of agent support

For reviewers. It states what each part trusts, what an agent can still reach and
where to check it. Code decides if this page disagrees.

## Who is not trusted

- **The agent and everything it starts**, including build scripts and packages.
- **Text the agent sees**: pages, file names, window titles, tool output.
- **The model's reply** to Ask.
- **Names a client gives itself.**

The person, the Shell process, systemd's user manager and the installed A5OS files
are trusted. So is any program that runs as the person outside a sandbox, because
nothing here can stop it. Every claim below is about an agent *inside* a sandbox
unless it says otherwise.

## What an agent can reach

| | Terminal or ordinary workspace | Sandbox, default | Sandbox with `--actions` |
| --- | --- | --- | --- |
| Home folder | Yes | No. A private home and a copy of one project | After a prompt: file names, and the text in PDFs and images of one folder |
| The person's sign-ins and keyring | Yes | No | No |
| Session bus, systemd, Wayland, X11 | Yes | No | No |
| Network | Yes | Its model's hosts, through a proxy | Same |
| Own model sign-in | The person's | A copy of a separate one, which it can read, misuse and keep | Same |
| Search file names, list windows, ask for attention, open apps and Settings pages | Through a prompt, or directly without one | No | After a prompt, until the workspace stops |
| Take the keyboard focus | Refused by the broker, possible directly | No | Never |
| Change a setting or open a file in its app | Refused by the broker, possible directly | No | A prompt every time |
| Power, packages, deletion, accounts | Not offered, possible directly | No | Not offered |

**Prompts protect the person only from a sandboxed agent.** For any other program
they are a courtesy. The interface must never suggest more.

## Boundaries

### 1. Sandbox and host

The strongest boundary, and the only one that must hold against a hostile agent.
[`bwrap.rs`](../../../desktop/sandbox/src/bwrap.rs) builds an empty root and
[`filter.rs`](../../../desktop/sandbox/src/filter.rs) the system call filter.
`--disable-userns` blocks nested namespaces. Ubuntu's AppArmor restriction could have hidden
a weakness there, so it was tested without that restriction as well.

- **Enforced by** kernel namespaces, bubblewrap, seccomp and the absence of host sockets.
  Nothing falls back to an unsandboxed start.
- **Still reachable:** the project copy, allowed hosts, the sandbox sign-in and the
  channels below.
- **Tested by** [`tests/agent-sandbox.sh`](../../../tests/agent-sandbox.sh): 28 attacks that
  work outside and fail inside. Wayland, PipeWire, systemd and agent sockets are stand-ins.
  **On Debian's kernel** (7.3.11+deb14, no AppArmor restriction, where ordinary programs can
  create privileged namespaces) 27 attacks ran and failed. The last one, reading files open only
  to a group, was skipped because the test account can read none. `viewer.py` adds eight attacks
  on the person's desktop through **View**.
- **Not tested:** a real client.

Host code that reads bytes an agent controls:

| Channel | Host side | Danger to look for |
| --- | --- | --- |
| The door, terminal and port streams | [`door.rs`](../../../desktop/sandbox/src/door.rs) | Lengths, descriptors or paths accepted from inside |
| `/run/a5os/host`: browser requests and state | [`host.rs`](../../../desktop/sandbox/src/host.rs), [`browser.rs`](../../../desktop/sandbox/src/browser.rs) | A third operation, or Chromium flags chosen inside |
| The browser's disk | `fuse2fs`, as the person and outside the sandbox | File names and data that an agent chose, through pages and downloads |
| The copy of the sign-in | [`signin.rs`](../../../desktop/sandbox/src/signin.rs) compares it with the saved one, and keeps nothing else | Bytes that become the saved sign-in |
| Proxy | [`proxy.rs`](../../../desktop/sandbox/src/proxy.rs), [`tls.rs`](../../../desktop/sandbox/src/tls.rs) | Reaching loopback, the LAN or an unlisted host |
| Git bundle, inbox and outbox | [`project.rs`](../../../desktop/sandbox/src/project.rs), [`paths.rs`](../../../desktop/sandbox/src/paths.rs) | Links, hooks, filters or configuration used on the host |
| Desktop actions | `agent-actions --workspace`, boundary 2 | Speaking for another workspace |
| Pixels and terminal text | TigerVNC viewer, tmux | Escape sequences, decoder bugs, native dialogs and clipboard text that the server can cause |
| PDFs and images, with `--actions` or in Preview | [`files.rs`](../../../desktop/broker/src/files.rs) refuses agents everything in `~/Agents/sandboxes`. [`sandbox.rs`](https://github.com/a5os-project/a5os-apps/blob/main/preview/src/sandbox.rs) runs Poppler, ImageMagick and Tesseract without a home, network or bus | A file that gets past the first, or a decoder that runs without the second |
| Files the person opens from the outbox, an exported branch or a `--write` folder | The default app, Git, build tools | Code that runs, addresses that are fetched, a file swapped after review |
| Files under `~/Agents/sandboxes` | Harbor's name search, Lumen | A planted file that ranks first |
| Reported state, its text and the unit name | [`presence.js`](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/presence.js), [`reach.js`](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/reach.js) | Text that looks like Shell's own, or a row that hides what a workspace can reach |

### 2. Callers and the action broker

[`caller.rs`](../../../desktop/broker/src/caller.rs) accepts `workspace:NAME` only from a
process in `a5os-agent-NAME.service` whose command ends in `--sandbox`. `label:NAME`
proves nothing. `ActionId::allowed` in
[`catalog.rs`](https://github.com/a5os-project/a5os-apps/blob/main/actions/src/catalog.rs) is the single rule about who may
ask for what. [`broker.rs`](../../../desktop/broker/src/broker.rs) must check it, the
permission, the lock and cancellation again before each step.

- **Enforced by** the socket only that sandbox can see, and by systemd's record of the unit.
- **Still reachable:** everything in the last column above, after a prompt. A permission for
  file names covers the whole home folder.
- **Focus.** No agent action moves the keyboard. The bridge puts a window that an agent opened
  behind the current one and gives the focus back if the app takes it. This ends after two
  minutes, or after 30 seconds for a window that does not name its app, so an app that starts
  more slowly can still take it. Locking the screen does not end it earlier.
- **Files.** The broker checks path, device, inode, size, change time and type again when it
  opens a reviewed file. None of that shows a write through memory that a program mapped before.
  So if a sandboxed agent could still change the file, the review covers its whole content, and
  the app gets a private read-only copy with exactly that content. This holds for shared
  folders, for project copies, for a file with a second name and for one that any program still
  has open for writing. Files over 256 MiB are refused then. Programs outside a sandbox can
  still swap a file in the moment before the app opens it.
- **Tested by** `desktop/broker/tests/session.sh`, by `tests/sandbox/actions.py` with real units, and
  by `tests/agents/desktop.sh typing` with real keys while an agent uses each action.
- **Not tested:** activation by systemd in a login session, real Bluetooth and sound.

### 3. The broker and Shell

[`desktop.js`](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/desktop.js)
and [`prompt.js`](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/prompt.js)
serve only the current owner of `org.a5os.Actions`. An unsandboxed program could take
that name. A forged dialog would return its answer to the forger, who gains nothing
it could not do already. Only `allowed` means yes. `blocked` also ends every permission of
that workspace. Early, held and queued input must
never produce it, and every argument must be visible exactly as it will be used.

- **Enforced by** the bus, which reports the name's owner, and by Shell's modal grab. An
  unsandboxed program can still press **Allow** by injecting input.
- **Still reachable:** nothing without an answer. Dialogs that end without **Allow** are limited
  to 4 in any hour for each workspace, and to 12 for all clients outside a sandbox together.
  [The worst case](presence.md#the-worst-case) has the numbers. A client outside a sandbox can use
  another's name and get it paused. A workspace that keeps changing its reported state can show a
  notification about every 30 seconds, also while it is blocked.
  Someone who types blindly and pauses for 0.7 seconds before and after Tab can still approve.
- **Tested by** `tests/agents/check.sh` with real key, pointer and touch input.
  They run on Debian's GNOME Shell in the VM, at both screen sizes.
- **Not tested:** a physical lock, Orca, a real full-screen app.

### 4. Ask and the model

Lumen shows what it sends, makes one request and never sends local search results
back. The reply is data: [`plan.rs`](https://github.com/a5os-project/lumen/blob/main/crates/ask/src/plan.rs) checks it
against the catalog and refuses paths and addresses. One bad step rejects the plan. It
runs only after the person picks **Run**. The broker accepts a plan only from the
focused Lumen window. [`reply.rs`](https://github.com/a5os-project/lumen/blob/main/crates/ask/src/reply.rs) stops a
client that reports any tool. The client runs only in the sandbox. Without it, or without a
sign-in there, Ask stops before it sends anything. When a step names a file, **Run** passes back
the identity of the file that was on screen, and the broker opens that file or none.

- **Enforced by** Lumen's parser, the catalog, the sandbox and the broker's checks of the focus
  and the file.
- **Still reachable:** a hostile page or clipboard text the person attaches can shape the
  proposed plan. It can only contain catalog actions, and the person sees each step.
- **Tested by** `lumen/tests/ask.sh` and `lumen/tests/gnome/ask.sh` with a mock client.
- **Not tested:** any real client's reply. The reader is written from public documentation.

### 5. Client installs

[`agent-clients`](../../../packages/a5os-desktop/usr/lib/a5os/agent-clients) lets npm download a
client without running its scripts. Then
[`agent-signatures`](../../../packages/a5os-desktop/usr/lib/a5os/agent-signatures) checks npm's
signature over the hash of every package that was unpacked, with a key that A5OS ships. Every
package must also be one that a checked package asks for. `npm audit signatures` does neither, so
a registry that changed its answer could have passed. The check proves what npm published, not
that it is safe. Catalog commands come only from the root-owned file. Settings never reads or
shows a credential.

- **Enforced by** the shipped key, a staging folder and one final rename. A new key at npm stops
  installs until A5OS is updated.
- **Still reachable:** a signed release that is malicious, or an older signed one. An installed
  client runs as the person with full access, unless it is started in a sandbox. Programs
  outside the catalog, such as OpenCode, install without this check.
- **Tested by** `tests/agent-registry.py` with a registry that lies in 17 ways, on npm 11 and on
  Debian's npm 12, and once by hand with both real clients.
- **Not tested:** a real sign-in.

### 6. Private desktops

`agent-mcp` reaches the desktop it started, or the sandbox it runs in, and never the
login session. Outside a sandbox its programs still run as the person.

- **Enforced by** the random workspace name and a check that both buses belong to its unit.
  This prevents mistakes. It is not a barrier against a hostile program.
- **Still reachable:** the person's files, through any app started there.
- **Tested by** `tests/agent-mcp.py` with real Chromium, Calculator and Settings.
  The private document portal and Chromium also pass in the Debian VM.
- **Not tested:** Electron and Qt.

## Known gaps

The [user guide](../../../packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md)
tells people about each of these.

- An agent can send anything it can read to a host it may use, and can spend the
  sandbox sign-in's quota. A copied sign-in outlives `logout`, until it is revoked at the
  provider.
- Codex renews its sign-in about once a week, going by its source. The renewed one stays in the run that got it,
  because nothing in it proves whose account it is. The person then signs in again.
- Code in an exported branch is only as safe as the person's review.
- Running Git or a shell inside the project copy or a `--write` folder on the host can run
  agent code. In the VM, `git status` was enough.
- A socket created in a shared folder after the start is reachable from inside.
- A page on a `--publish` port gets the cookies of every other port of `127.0.0.1`.
- An attached terminal shows what the agent chooses, including a false password prompt.
- `--network full` reaches services on this computer's LAN and VPN addresses.
- Without a sandbox, a crash in `agent-browser` or on a private desktop still opens the window for
  crashed apps, as if an app of the person had closed.
- Chromium runs in its own Flatpak scope, so a workspace's memory limit misses it.
- There is no disk quota, except 1 GiB for each browser.
- Kernel, tmux, viewer and Chromium bugs are out of reach. Use a VM for hostile code.

## Found while testing on Debian

- **Sharing `/home`, fixed.** `--read` and `--write` refused `/home` only when it held the
  person's own home or when the scan found keys or sockets. A person whose home is
  elsewhere could have shared files that other accounts left readable. Only a person can
  share a folder, never an agent. `/home` is now always refused.
- **An X11 display, false alarm.** In a container rehearsal, one of the attacks connected to
  display `:0` from a sandboxed desktop. The workspace's own private display is always `:0`,
  and the decoy outside had the same number. The attack now identifies the decoy by its
  size. In the Debian machine it found 1920x1080, its own display, and not the 640x480 decoy.
- **A stopped server beside a sandbox, fixed.** `agent-actions` inside a sandbox reported an
  error when its server was killed with requests unread. It now ends quietly. No request was
  answered or repeated.

## Found by an independent review

A review of commit 5706f95a on Debian found no way out of the sandbox. The holes were in host
programs that trusted what came out of it. Each fix has a test that fails on the old code.

| Finding | Now | Test |
| --- | --- | --- |
| One workspace could replace the Codex sign-in for all others and for Ask | Each run has a copy, and nothing comes back | `tests/sandbox/signin.py` |
| PDFs and images from an agent were decoded with the person's rights | Decoders run in a sandbox, and agents get nothing from `~/Agents/sandboxes` | `apps/preview/src/sandbox.rs`, `desktop/broker/tests/files.py` |
| **View** could show a real password dialog | The viewer has no dialogs, clipboard or log | `tests/sandbox/viewer.py` |
| An agent could focus its own window while a password was typed | Agents never move the focus | `tests/agents/desktop.sh typing` |
| Dialogs could wear a person down | Growing pauses, and **Block This Workspace** | cases `pacing`, `pauses` and `block` |
| A planted file could rank first in Ask | The search leaves out `~/Agents/sandboxes` | Harbor's unit tests |
| A file could be swapped between review and **Run** | The exact file is bound to the plan. Of a file that an agent can change, the app gets a private copy | `desktop/broker/tests/files.py`, `swap.py` |
| A text file named as a video made Player fetch an address | Player follows nothing, and agents cannot open playlists or torrents | `apps/player/src/mpv.rs` |
| The sandbox sign-in could not be removed in Settings | It can, with advice on revoking it | `ai_page` |
| The npm check did not cover the installed files | It does, with a shipped key | `tests/agent-registry.py` |
| Ask could leave the sandbox without a word | It runs only there | `lumen/crates/ask/tests/run.rs` |
| The browser could fill `/run/user` | It has a disk of its own with a limit | `tests/sandbox/browser.py` |
| “Sandboxed” read the same for every policy | The row names network, folders and desktop access | case `reach` |

Found while the second review ran:

| Finding | Now | Test |
| --- | --- | --- |
| A sandboxed agent could crash its browser and so open the window “Chromium closed unexpectedly”, as often as it liked | Nothing in or beside a sandbox reaches the crash handler | `tests/sandbox/crash.py` |
| The protections in `desktop.js` and `crash.js` could fight over the focus after an extension was switched off | Each respects what the other returned | `tests/agents/desktop.sh crash` |
| An app that an agent opened just before the screen locked had the focus after unlocking | The protection stays while the screen is locked | the same |
| An agent could change a reviewed file through memory it had mapped before, which leaves no trace | The review covers the whole content, and the app gets a copy | `desktop/broker/tests/swap.py` |

## Not yet proven

- A real client signing in, working and refreshing its token inside the sandbox.
- The dialog with a physical lock screen and with Orca.
- The broker started by real systemd activation in a login session.
