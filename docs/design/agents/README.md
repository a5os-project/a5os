# Agents on the A5OS desktop

Status: **implemented** on the `agent/desktop-agents` branch for Debian 14, and not
released. No real AI client has signed in or answered through it yet.
[Trust boundaries](trust.md) lists what an agent can reach and what is still unproven.
[First real sign-in](first-sign-in.md) has the steps to test it with a real client.

A5OS already gives coding agents private desktops, worktrees and resource
limits. This design lets a person ask for something on their own desktop, see
what an agent is doing and decide what it may touch.

| Design | Question it answers |
| --- | --- |
| [1. Desktop actions](actions.md) | What can an agent ask the desktop to do? |
| [2. Ask from Lumen](ask.md) | How does a person make a request? |
| [3. Agents in the top bar](presence.md) | What is running, and what needs me? |
| [4. Sandboxed workspaces](sandbox.md) | What can an agent reach? |
| [5. Screen understanding](perception.md) | How does an agent use an app reliably? |
| [6. Setup](setup.md) | How does a person connect a client? |

## Shared contracts

These decisions bind all six designs. Changes the designers asked for are already
included here.

### Trust

1. **The sandbox is the boundary. A prompt is not.** An agent running
   as the user outside a sandbox can already call `gsettings`, use the session
   bus and read the home directory. Confirmation there guards against mistakes
   by a cooperative client. It becomes enforceable only when the
   [sandbox](sandbox.md) withholds the session and accessibility buses, the login
   session's Wayland and X11 sockets and every systemd socket. The action broker is
   then the sole route to desktop actions. User-facing text must not claim more.
2. **Reads disclose data.** File names, window titles and recognized text can
   reach a cloud model. Reads of the real desktop need a grant, even though they
   change nothing. On a private desktop, connecting `agent-mcp` is the grant.
3. **Client names are labels.** An MCP client names itself. Never treat that
   name as authenticated. A sandboxed workspace is identified by its own socket.
4. Tool output, file names, window titles and page text are untrusted data.
   They never approve an action or widen a grant.

### Components

| Component | Name | Owner |
| --- | --- | --- |
| Action catalog, types and validation, without GTK | Crate `a5os-actions` in `apps/actions` | Design 1 |
| Broker, the only component that checks grants and runs agent actions | `/usr/lib/a5os/actions`, D-Bus activated as `org.a5os.Actions` at `/org/a5os/Actions`. Exits when idle | Design 1 |
| MCP server for the real desktop, separate from `agent-mcp` and opt-in | `agent-actions` over stdio | Design 1 |
| Ask mode | `?` prefix in Lumen | Design 2 |
| Names-only file search | `FileNames` interface in Harbor, used by the broker and Lumen | Design 1 |
| Window and Settings bridge | `org.a5os.Agents.Desktop` in `agents@a5os` | Design 1 |
| Status, confirmation prompt and stop control | Shell extension `agents@a5os`, prompt interface `org.a5os.Agents.Prompt` | Design 3 |
| Workspace state | `agent-state` command, reported through systemd | Design 3 |
| Sandbox launcher and policy | `agent-start NAME --sandbox` in the existing dispatcher, helper `agent-sandbox` | Design 4 |
| Accessibility and launch tools on private desktops | Existing `agent-mcp` | Design 5 |
| Client catalog, default client and setup page | `/usr/share/a5os/agents/clients.json`, crate `a5os-clients`, schema `org.a5os.agents`, Settings → AI | Design 6 |

`agent-mcp` keeps controlling private desktops only. It never gains access to
the login session. `agent-actions` never accepts coordinates, key presses or
shell text.

### Actions

An action has a stable ID, typed arguments, a typed result and one tier.

| Tier | Meaning | Default for an agent |
| --- | --- | --- |
| `read` | Returns information, changes nothing | Ask once per client and scope, then allow until revoked |
| `navigate` | Visible and trivially undone, such as opening a page in Settings | Same as `read` |
| `change` | Alters a setting or state | Confirm every time |
| `excluded` | Power, credentials, package changes, deletion, purchases, sending | Not offered to agents |

A sandboxed workspace's grants end when it stops, because its name can be reused.

The catalog: `files.search`, `files.reveal`, `files.open`, `windows.list`,
`windows.attention`, `windows.focus`, `apps.launch`, `settings.open`, `settings.set`
(allowlisted keys only) and `documents.recognize_text`. `windows.focus` is only for a
plan that the person approved in Lumen. **No agent ever takes the keyboard focus.** It can
mark a window as needing attention, and what it opens stays behind the current window.

### Approval

- The broker asks `agents@a5os` to confirm. The dialog shows the action's own
  description and exact arguments, never text written by the model as if it
  were the system's. Cancel has initial focus. Lock, timeout, a missing
  extension or a closed client means **no**.
- Lumen's review list is the approval for a plan made in Lumen, so there is no
  second prompt. The broker accepts it only from the focused Lumen window. It asks
  Lumen's Shell bridge through a new `IsFocused` method.
- An approval covers one exact action and arguments, once.

### Model access

- A5OS ships no model, account or API key. Lumen asks the user's default client
  through an adapter in the client catalog. For Ask, the client runs without
  tools and returns proposed actions as data. It never runs them itself.
- Show the context being sent before it is sent. Attach nothing silently. Each request
  is one model call, and local search results are never sent back.

### Rules every design keeps

No polling where events exist, no always-running service, no screen recording,
no background indexing. Rust for logic and small nonblocking GJS modules for
Shell. Every component can be turned off by itself and restores stock behavior.
Client installation and registration stay explicit and per account. Nothing
writes personal settings from maintainer scripts. Tests use private buses,
temporary homes and mock clients, never a real account or model.

## Delivery order

Step numbers refer to the **Delivery** section of each design. Each step is one
pull request, and each milestone is useful without the next.

| Milestone | Steps | A person can |
| --- | --- | --- |
| **0. Repairs** | 5.1, 4.1 | Run agent workspaces without disturbing the login session, and keep the personal Chromium profile out of agent browsers |
| **1. See and act** | 3.1–3.3, 3.6, then 1.1–1.5 | See agents in the top bar, stop them, and let one search file names, switch windows or open a Settings page |
| **2. Connect** | 6.1–6.4, 6.6, 6.7, 3.4, 3.5, 3.7, then 5.2–5.7 | Set up a client without pasting JSON. Agents press controls by name |
| **3. Ask** | 1.6, 6.5, 2.1–2.4 | Type `?` in Lumen and approve a plan, using Claude Code |
| **4. Contain** | 4.2–4.9, 1.7, 6.8, then 2.6 | Run an agent that cannot reach the rest of the account. Ask moves into the sandbox |
| **5. Change things** | 1.8 with 6.9, 1.9, 2.5, 2.7, 6.10, 3.8, 4.10 | Approve changes with undo, finish `? turn off Bluetooth and open my latest invoice`, and use Codex for Ask |

Agents get no action that changes the real desktop before milestone 4 is done.
Milestone 1 needs a line in the agent guide for registering `agent-actions` by
hand, which milestone 2 replaces.

## Problems found in today's code

These do not depend on the design. Milestone 0 covers the first three.

| Problem | Evidence |
| --- | --- |
| A portal-using app in a private desktop can replace the login session's document portal mount. Flatpak apps then cannot open files chosen through a dialog | [Design 5](perception.md#problems-found-in-todays-workspaces). The mount was missing after the designer's test |
| A workspace without a display can replace the login session's accessibility socket | Reproduced in a scratch directory, [Design 5](perception.md#problems-found-in-todays-workspaces) |
| Agent browsers can read the personal Chromium profile directory | Tested, [Design 4](sandbox.md#what-exists) |
| Apps on private desktops never register for accessibility | Tested, [Design 5](perception.md#problems-found-in-todays-workspaces) |
| `bubblewrap` is used by tests but not declared in [`control.in`](../../../packages/a5os-desktop/control.in) | Read from the manifest |
| **Reduce Motion** in [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/system.rs) binds a switch to `reduced-motion`, which is an enumeration. It probably does nothing | The same binding failed in an isolated test |

## Test before building on it

| Assumption | Design | If it fails |
| --- | --- | --- |
| Claude Code returns structured output with every tool turned off | 2, 6 | Parse and validate plain JSON text |
| A real client signs in and works inside the sandbox through the proxy. Codex must also refresh its token there | 4 | Milestone 4 changes shape. Try this first |
| The seccomp filter and Debian's kernel allow the sandbox as designed. Run `tests/agents-vm/run.sh` | 4 | Adjust the filter before shipping |
| Settings takes focus when an agent opens a page | 1 | Pass a launch token |
| Chromium still starts with every bus name removed except Flatpak's portal | 4 | Give the browser its own private bus |
