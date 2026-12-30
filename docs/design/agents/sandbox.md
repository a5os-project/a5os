# Sandboxed workspaces

Status: **implemented**, steps 2 to 10 under [Delivery](#delivery). Part 4 of
[agents on the A5OS desktop](README.md). No real client has signed in or sent a prompt inside yet.
The code is in [`desktop/sandbox`](../../../desktop/sandbox).

## What a person gets

`agent-start fix-parser --sandbox --client codex`, run in a project, gives the agent a copy
of that project, a private home and the hosts its model needs. It cannot see the rest of the
home directory, the desktop or other workspaces. Attach, list and stop work as today.

```text
$ agent-sandbox show fix-parser
Project   ~/Agents/sandboxes/fix-parser/tree (copy of ~/Projects/demo at 1a2b3c4)
Can read  system programs, history of ~/Projects/demo, Cargo and npm caches
Network   2 model hosts for codex
Blocked   static.crates.io. Allow with: agent-sandbox allow fix-parser static.crates.io
Sign-in   codex, separate from your own. Programs the agent runs can read it.
$ agent-sandbox export fix-parser
Created branch agent/fix-parser in ~/Projects/demo (2 commits). Review before merging.
```

## What exists

- [`a5os-agent`](../../../packages/a5os-desktop/usr/bin/a5os-agent) runs each workspace as
  the user unit `a5os-agent-NAME.service` with a tmux server on the socket `a5os-NAME`.
  Desktops add Xvfb, Openbox and a private bus. It clears display, bus and SSH variables,
  which is not isolation. The [guide](../../../packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md)
  says workspaces share the account, home directory and network.
- [`agent-chromium`](../../../packages/a5os-desktop/usr/lib/a5os/agent-chromium) runs the
  Chromium Flatpak with `--nofilesystem=home`. A test with those options could still read the
  person's own Chromium profile directory, because Flatpak mounts the app's data directory.
- [`control.in`](../../../packages/a5os-desktop/control.in) lists Podman, `slirp4netns` and
  `xdg-dbus-proxy` but **not bubblewrap**, which arrives through Flatpak.
  [Two](../../../tests/power/prompts.sh) [tests](../../../tests/harbor-default.sh) use it.

## Mechanism: bubblewrap

A new Rust helper, `/usr/lib/a5os/agent-sandbox` (crate `a5os-sandbox` in `desktop/sandbox`),
runs one `bwrap` per workspace. The dispatcher keeps the commands and the unit.

| Tested here | bubblewrap 0.12.0 | Rootless Podman 5.8.6 |
| --- | --- | --- |
| AppArmor label inside | `bwrap//&unpriv_bwrap (enforce)` | `crun (unconfined)` |
| Agent can create a privileged user namespace | **No** | **Yes** |
| Playwright's Chromium with its own sandbox | Fails, "No usable sandbox" | Works |

Podman runs nested sandboxes by giving agent code the privileged namespaces that Ubuntu's
policy withholds. Bubblewrap keeps that kernel surface closed and needs no images. In
exchange, the browser must run [beside the sandbox](#browser).

**Test conditions.** One Ubuntu 26.10 computer with kernel 7.3, an NVIDIA GPU and
`kernel.apparmor_restrict_unprivileged_userns=1`. A stock VM and the AppArmor setting switched off
are [still untested](#tests).

Options: `--unshare-user --disable-userns --unshare-pid --unshare-ipc --unshare-uts
--unshare-cgroup --unshare-net --die-with-parent --new-session --cap-drop ALL --clearenv`. The
second blocks nested namespaces by itself: `unshare` fails with the limit's error, not AppArmor's. All
arguments travel through `--args`, so a sign-in token never appears in `ps`.

A seccomp filter also denies

- `keyctl`, `add_key`, `request_key`, `bpf`, `perf_event_open`, `userfaultfd` and `pidfd_getfd`,
- `io_uring`, whose operations open sockets without passing a filter,
- socket families other than Unix, IP and netlink, and every 32-bit program.

A change of the core limit seems to work and does nothing. `agent-sandbox` sets that limit to 1 for itself, so
the sandbox, the browser, the viewer and every helper beside them inherit it. **1 is the only value with which
the kernel starts no crash handler.** That handler would run outside, read and store the memory of a crashed
program, and open a window for what looks like the person's own app. Lowering the limit to 0 would bring it back. Programs
such as gpg do that for their own safety and stop on an error, so they hear that it worked. A sandbox does not
start for an account whose highest limit is 0. `coredumpctl` lists nothing from a workspace.

`/proc/keys` listed the host's keyrings in spite of the filter, so `/dev/null` covers it.

```text
a5os-agent-NAME.service
└─ agent-sandbox serve        outside: policy, proxy, broker socket, browser
   ├─ tmux server             outside: panes run "agent-sandbox enter NAME"
   ├─ agent-actions           outside: one for each connection, up to four
   └─ bwrap
      └─ agent-sandbox inner  inside: starts programs, relays loopback
         └─ shell, client, builds, and the private bus, Xvfb and Openbox
```

The unit's command stays `a5os-agent server NAME KIND`, followed by `--sandbox`, so the
[top bar](presence.md) and the broker can recognize it.

**The door.** `serve` passes `inner` a listening Unix socket. Host commands use it to run a
program on a terminal allocated inside, or to reach a port inside. It carries length-limited
bytes. The host accepts no descriptors, paths or commands back, because the agent shares
`inner`'s user ID and can take it over. Text from inside loses its control and direction characters
before it reaches a terminal, the journal or the top bar.

**tmux stays outside.** In a test, a sandboxed tmux server made an attaching host client run a
command on the host through `detach-client -E`. With the server outside and its socket hidden,
panes exchange only terminal bytes and existing `send-keys` commands keep working. Set
`set-clipboard off` and `allow-passthrough off`. Set `default-command` to `agent-sandbox enter
NAME` and start the server outside `tree/`. Otherwise a new window or split would open a host
shell, which tmux does by default. tmux skips settings it does not know, so `serve` reads these back
and stops if one is missing.

## Filesystem

The root starts empty. Only these paths exist:

| Path inside | Source | Access |
| --- | --- | --- |
| `/usr` and its links, `/etc` | System. Hide `ppp`, `chatscripts`, `cups` and every file that only the person's groups may read. Replace `machine-id` | Read |
| `/tmp`, `/run`, `/var/tmp`, `/dev`, `/proc` | Private. No GPU, KVM or FUSE | Write |
| `$HOME` | `~/Agents/sandboxes/NAME/home` | Write |
| `~/Agents/sandboxes/NAME/tree` | Project copy, same path inside and out | Write |
| Source repository's Git objects | Same path | Read |
| Client executable, `~/.local/share/a5os/agent-tools` | Resolved real paths | Read |
| `~/.cargo/registry`, `~/.npm/_cacache`, `~/.cache/uv`, `~/go/pkg/mod` | Overlay. Writes stay in the workspace. `--no-caches` omits them | Private copy |
| `--read DIR`, `--write DIR` | Same path | As granted |

- Never mount all of `~/.cargo`, `~/.npm` or `~/.config`, which can hold tokens.
- Supplementary groups stay active inside, so never mount `/var/log`, the host `/run` or a
  container manager's socket. Membership of `adm` or `lxd` could open them.
- Resolve a grant once and pass it with `--bind-fd`. Refuse the home directory, its parents, every
  hidden folder in it, `~/snap`, `~/Agents`, system folders and anything with `.ssh`, `.gnupg`, `.aws`
  or `.password-store` inside. Refuse folders with sockets, since a read-only mount still allows
  connecting. Checked at every start. **A socket created later in a shared folder is reachable.**
- The host never follows links in `home/`, `tree/` or a cache layer. Policy and logs sit beside
  those directories, outside the sandbox. The kernel lets the agent rename the parent of a mount point
  and leave a link there. The next start then refuses and names the path.
- A cache that is itself a link is skipped. Overlays need a file system with user attributes. If one
  cannot be mounted, nothing starts, and `--no-caches` avoids them.

### Git

A linked worktree needs write access to the main repository's objects and refs, so an agent
could alter `main`. Read-only mounts of `config` and `hooks` do not help. In a test, the
sandbox renamed `.git` and put its own configuration in its place.

1. `agent-start` runs `git clone --shared --no-checkout` into `tree/` without templates or hooks, removes
   the remote and creates `agent/NAME` at HEAD. `refs/a5os/sandbox/NAME` in the source keeps the base commit.
2. Checkout runs inside, so repository filters cannot reach the host. Uncommitted edits are
   excluded, as with `agent-worktree`. Only the person's Git name and email are passed in.
3. The agent commits normally. New objects go to the copy.
4. `agent-sandbox export` streams out a size-limited Git bundle made inside. The host fetches
   it with `fetch.fsckObjects=true` and hooks disabled, and never rewrites an existing branch. A second
   export becomes `agent/NAME-2`. The limit is 1 GiB.

`export`, `put` and `remove` also work on a stopped workspace. They start a short sandbox with only its
own files and no network, because host Git and host programs must not open them. The agent can read the whole
object store, including other branches and old secrets. Submodules and LFS files are not copied
at first. Folders outside Git need `--write DIR`, which is refused for repositories.

> [!WARNING]
> Do not open a shell or run Git in `tree/`. In a test, `git status` ran a command from the
> copy's configuration, even from a nested repository. Shell prompts can run Git too.

## Sign-in

The person's client folders are never mounted. `agent-sandbox login CLIENT` runs the client's
own sign-in inside a sandbox and keeps a **separate** credential for sandboxed workspaces. The
[client catalog](setup.md) names its kind:

- `token`, such as `claude setup-token`, which prints a token and saves nothing. The helper then
  asks the person to paste it at a prompt that shows no characters, and keeps it in the login
  keyring. The door sets it as `CLAUDE_CODE_OAUTH_TOKEN` for the client.
- `file`, such as `auth.json` from `codex login --device-auth`. Only `login` writes the saved file in
  `~/.local/share/a5os/sandbox/CLIENT/`. Every start and every `once` puts a copy in the private home.
  It is an ordinary file, because Codex 0.180.0 renames a new one into its place. The copy is
  removed at the end, and after a crash by `ExecStopPost` or the next start.

**Nothing comes back from a copy.** Codex renews its sign-in with a refresh token, which is a plain string
without a name in it. A program inside could put somebody else's token beside the real account names. Only the provider
could tell, and later workspaces and Ask would then work in the other account.

This has a cost. A renewal ends the saved refresh token, so new and restarted workspaces, others that are running, and Ask
can then fail until the person runs `agent-sandbox login codex` again. By its source, Codex renews
shortly before its access token expires, or after eight days if the token has no date. The helper notes that a copy
changed, and the next start says what to do. An agent can cause that sentence but not choose its words. After a crash
it is missing. Renewing the saved sign-in outside every workspace would remove the cost. That is not built.

Sign-in needs more hosts than daily use, so the catalog lists them separately and the proxy allows
them only while `login` runs. The person opens the printed address in their own browser.

Do not copy a host credential, because rotating tokens could sign out the other copy.
**Anything running in the workspace can use this sign-in**, including build scripts. It can
spend quota and do whatever the provider allows for that token. SSH and GPG keys, the keyring,
browser profiles, GitHub tokens and other clients' sign-ins stay hidden. The person pushes from
the host after export.

## Network

| `--network` | Reach | Enforcement |
| --- | --- | --- |
| `offline` | Private loopback | The kernel. The namespace has only `lo` |
| `hosts` (default) | The client's model hosts and `--allow-host` | Same namespace. The only exit is a proxy in `serve` |
| `full` | Internet, LAN and VPN | The same namespace, which `pasta` joins from outside |

In `hosts` mode, `inner` relays `127.0.0.1:3128` to the proxy, and the usual proxy variables
point there. Programs that ignore them fail. The proxy accepts `CONNECT` to listed names on
port 443 or an explicit `HOST:PORT`. It resolves names itself, refuses address literals and
private addresses, and requires the TLS server name to match. It logs hosts and decisions,
never paths. `allow` and `deny` apply at once. `--allow-host packages` adds the npm, PyPI,
crates.io and Go registries. Git over SSH needs `full`.

**Pasta must not wrap bubblewrap.** An earlier version of this design ran `bwrap` under `pasta`. In a
test the agent was then root with every capability and without the AppArmor label. Now bubblewrap starts
first and waits, and `serve` enters the namespace that owns its network to start `pasta
--config-net --netns-only --no-map-gw`. Automatic port forwarding is off (`-t`, `-u`, `-T`, `-U none`),
because it would lead to services on host loopback. Pasta answers name lookups at `169.254.53.53`.

**Loopback.** Servers inside bind to a private `127.0.0.1`. `--publish PORT` forwards a host
loopback port to one. Browsers share cookies across ports, so prefer `agent-view` to a personal
browser. `--allow-local PORT` lets the workspace use one host service, such as a database. Ports below
1024 and 3128 are refused, and a published port that is taken stops the start.

**Not enforceable.** An allowed host can receive anything the agent can read, including through
an attacker's account at the same model provider or registry. The proxy cannot see inside TLS.
In `full`, tests reached the LAN router and a host service on the VPN address. They could not
reach host loopback. In `hosts` mode the proxy also refuses names that lead to this computer or its
local network, even at public addresses.

## Sockets, desktop and browser

| Route | Treatment |
| --- | --- |
| Session, system and accessibility buses | Not mounted. The private bus runs **inside**, because D-Bus activation starts programs wherever the bus runs |
| Abstract sockets | Blocked by the network namespace. On the host network, the login display's socket accepted a connection and only its cookie stopped use |
| Wayland, X11, PipeWire, portals, systemd including `notify`, journal, SSH and GPG agents, keyring, tmux, Podman | Not mounted. Host processes are hidden too |
| `/run/a5os/host` | Two operations handled by `serve`: `browser`, and `state` in the [format of the top bar](presence.md#reporting-state), checked again and at most ten a second |

**Private desktop.** Xvfb and Openbox run inside, since clients can attack an X server and
Openbox runs commands from configuration the agent can edit. A test passed, including
accessibility activation and a screenshot. It needed an existing `/tmp/.X11-unix` and Mesa
chosen with `__EGL_VENDOR_LIBRARY_FILENAMES`, because NVIDIA's library crashed Xvfb.
`inner` sets the two accessibility variables from [Design 5](perception.md#reaching-the-private-bus)
and mounts the control lock file read-only. `agent-screen` uses the door. `agent-view` runs its VNC server inside and relays it to the
viewer's private socket.

**The viewer.** An agent can replace that server, so the viewer accepts one kind of connection, without a
password, and shows no dialogs. Its clipboard and log stay off, and it may use 1 GiB of address space.
TigerVNC 1.15 and 1.16 put clipboard text that nobody asked for on the desktop even with
`AcceptClipboard=0`. Only `MaxCutText=0` stops that. `agent-view` uses the same options without a sandbox.
The agent still chooses the picture, the size and title of the window, which always ends in “TigerVNC”, the pointer's shape
and the bell. With `--control` it can also switch Caps Lock. It can draw a password dialog, but without `--control` nothing
typed there reaches it.

### Browser

Chromium runs outside, in its own Flatpak sandbox with less access than today. Inside, `agent-browser`
and `agent-playwright` ask `serve` through `/run/a5os/host`. `serve` uses fixed Chromium flags and
relays the DevTools pipe as bytes. Up to four browsers run at once, always without a window, so
`agent-screen NAME open` refuses.

- A private `HOME` hides the personal profile. It is deleted when the browser closes.
- Each browser writes to a file system of its own with 1 GiB, which `fuse2fs` serves from a file without a
  name in the workspace's folder. It holds the home, `/tmp` and `/run/flatpak/app`. Those used to lie in `/run/user`,
  which every program of the login session needs and an agent could fill. The size of the file system is the
  limit. When its server ends, the file is gone, and `ExecStopPost` or the next start unmounts what a crash left.
  Sockets and Flatpak's notes stay in the runtime folder, so their paths stay short and `serve` can still find what to end.
  Without `fuse2fs` the browser refuses to start.
- `serve` reads the permissions of the installed version at each start and takes every one back. An
  unknown kind of permission stops the start. `flatpak run --sandbox` would do this by itself, but
  Chromium's own sandbox crashed with it.
- Both D-Bus addresses lead to a **private bus**. It can start Flatpak's portal, which Chromium needs for
  its own sandbox, and nothing else. The test found exactly two names there: the bus and that portal.
- `--unshare=network` leaves only `lo`. A relay in the Flatpak connects Chromium to `serve`. Loopback
  addresses lead into the workspace. The host list applies to the rest. With `full`, the workspace opens
  those connections itself, so the browser reaches exactly what its programs reach.
- Flatpak moves the browser into systemd scopes of its own. `serve` ends them by the instance numbers in
  the private runtime folder, and `ExecStopPost` does so if `serve` was killed. **The workspace's memory
  and task limits do not cover the browser.** An agent can use up memory through it, with pages or with
  downloads to `/dev/shm` and the other folders inside that are memory.

`chrome://sandbox` reports “adequately sandboxed”. The pinned Playwright release ran a test over this
path after downloading through the proxy. A compromised browser could still ask Flatpak's portal to start
another Chromium, which gets the same limits.

### Nested sandboxes

| Program inside | Result | Instead |
| --- | --- | --- |
| Playwright's own Chromium | Fails with its sandbox on | Use the browser above. Never add `--no-sandbox` |
| Codex's command sandbox, clients that use `bwrap` | Fail. Codex's Landlock option failed too | The catalog turns off that layer, here only. Codex then runs most commands without asking, so the sandbox is what limits it |
| Rootless Podman, Flatpak | Podman failed, cause not isolated. Flatpak untested | Use an unsandboxed workspace or a VM |

## Desktop actions

With `--actions`, chosen when the workspace is created, `serve` listens on a socket mounted at `/run/a5os/actions` and sets
`A5OS_ACTIONS_SOCKET` inside. For each connection, up to four, it starts
[`agent-actions --workspace NAME`](actions.md#callers-and-grants) outside the sandbox with the
connection as standard input and output. Without `--actions` there is no socket.

- Only that workspace can see the socket, so the connection identifies it. The broker also
  checks that its caller belongs to the unit, which catches mistakes but not a hostile
  unsandboxed program.
- Grants end when the workspace stops. An action never adds a folder or host to this policy.
- Opening a file from `tree/` gives agent-written content to a host program. The broker
  refuses programs, launchers and web pages, and asks about everything else.

**Client connections.** The private home starts without the person's client settings. The first
start registers `a5os-screen`, the activity hooks and, with `--actions`, `a5os-actions` there,
using the same [catalog commands](setup.md#catalog) as Settings. A failure is only logged, and the next
start tries again. A client installed by mise is resolved with `mise which`.

## Policy and commands

`~/Agents/sandboxes/NAME/policy.json` (mode 0600) is the source of truth. The workspace sees a
read-only copy at `/run/a5os/policy.json`. Unknown fields and other versions are errors, because they
could be restrictions. `network.denied` lists model hosts that the person turned off.

```json
{"version": 1, "name": "fix-parser", "client": "codex", "read": [], "write": [], "caches": true, "actions": false,
 "project": {"source": "/home/user/Projects/demo", "base": "1a2b3c4", "branch": "agent/fix-parser"},
 "network": {"mode": "hosts", "hosts": ["static.crates.io:443"], "local": [], "publish": []}}
```

| Host command | Effect |
| --- | --- |
| `agent-start\|desktop NAME --sandbox [OPTIONS]` | Create, or restart with the saved policy |
| `agent-sandbox once CLIENT --schema FILE [--instructions FILE]` | One request for [Ask](ask.md), read from standard input, at most 1 MiB. Uses the catalog's `ask` options, an empty project, the model hosts and no tmux, actions or caches. The reply comes back on standard output, copied from the client's output or its one reply file, at most 64 KiB. Exits with 0 after a full reply and 1 otherwise. SIGTERM cancels. Everything else is deleted at exit |
| `agent-sandbox show NAME [--json]` | Active policy, mounts and blocked hosts |
| `agent-sandbox allow\|deny NAME HOST` | Change hosts now |
| `agent-sandbox grant NAME --read\|--write DIR` | Apply at the next start |
| `agent-sandbox put NAME FILE` | Copy one file into `~/inbox` inside |
| `agent-sandbox export NAME [--files DIR]` | A branch, or regular files from `~/outbox` without links or execute bits |
| `agent-sandbox login\|logout CLIENT` | Manage the separate sign-in |
| `agent-sandbox login --status CLIENT` | Print `Ready` or `Sign in to use` and exit with 0. Any other problem exits with 1 |
| `agent-sandbox remove NAME` | List unexported commits, confirm, then delete |

Inside, these refuse. `agent-job` runs its command directly, since the unit already has the
limits, and `agent-mcp` controls the workspace's own desktop. `A5OS_SANDBOX` holds the name.

## Failure and cancellation

- **Never fall back.** If `bwrap`, a mount, the filter or the policy fails, nothing starts. A
  probe inside first confirms the filter and no capabilities, nested namespaces, inherited files or extra
  interfaces. Only then does the terminal open.
- `agent-start NAME` without `--sandbox` refuses a name that has a sandbox.
- If `serve` dies, the network closes, the unit stops and systemd ends the browser. A canceled export
  leaves nothing, because its bundle never has a name.
- Units get `TasksMax=4096` and the desktop memory ceilings. There is **no disk quota**, except for the browser.

## Threats

Each blocked row names the test in [`tests/sandbox`](../../../tests/sandbox) that attempts it. In
`escape.py`, the same 27 attacks first have to reach their decoys outside the sandbox. They then run
inside with every kind of network. “Blocked” means that these attempts failed, not that none can succeed.

| Attack | Result | Tested by |
| --- | --- | --- |
| Read SSH keys, browser profiles, the keyring or other projects | Blocked | `escape.py`, `extras.py` for shared folders, `browser.py` for the browser |
| Change dotfiles, autostart entries, shared caches or the source repository | Blocked | `escape.py`, `extras.py`, `project.py` |
| Run host commands through D-Bus, systemd, tmux, X11 or Wayland | Blocked | `escape.py`. Wayland, PipeWire, systemd and agent sockets are stand-ins at the usual paths. The bus, X server and tmux are real |
| Reach host loopback, or the LAN in `hosts` mode | Blocked, except granted ports | `network.py`, `extras.py`, `browser.py` and unit tests of the address rules |
| Impersonate another workspace to the broker | Blocked from inside a sandbox | `actions.py`, with the real broker and real units |
| Run code on the host through the copy's Git configuration, filters, hooks or objects | Blocked for `agent-start`, `export` and `remove` | `project.py` |
| Leave links in `home/`, a cache, `~/inbox` or `~/outbox` for the host to follow | Blocked | `escape.py`, `extras.py`, `project.py` |
| Control the terminal or top bar with escape sequences | Blocked for tmux, `show`, `remove`, `agent-screen` and reports | `escape.py`, `desktop.py`, `project.py`, `signin.py` |
| Open a dialog on the desktop, or change its clipboard, through the VNC viewer | Blocked. The agent can still draw one inside the window | `viewer.py` |
| Sign later workspaces or Ask in to another account | Blocked | `signin.py`, `unit.py` after a crash |
| Misuse the workspace's model sign-in | **Not blocked** | |
| Send project contents or secrets in its history to an allowed host | **Not blocked** | |
| Plant code in exported work, such as a build script | **Not blocked**. Review before running it | |
| Run code when a person uses Git or a shell in `tree/` | **Not blocked**. Use export | `project.py` shows that it works |
| Read what a person types into an attached session | **Not blocked** | |
| Reach services on this computer's LAN or VPN address in `full` | **Not blocked** | |
| Exploit the kernel, tmux, the VNC viewer, Chromium or `fuse2fs` | Reduced only. Use a VM for hostile code | |
| Open the window for crashed apps, or feed the computer's crash handler | Blocked | `crash.py` in the Debian VM, `escape.py` |
| Fill the memory behind `/run/user` through the browser | Blocked | `browser.py`, `unit.py` after a crash |
| Tamper from an unsandboxed program, or fill the disk | **Not blocked** | |

## Tests

- Rust unit tests cover paths, policy versions, `bwrap` arguments, frames and host matching.
- [`tests/agent-sandbox.sh`](../../../tests/agent-sandbox.sh) runs eleven parts at the same time, each with
  a temporary home, fake credentials, mock clients and its own runtime folder. Name parts to run fewer,
  such as `escape`. `unit.py` and `actions.py` use uniquely named systemd user units.
- `A5OS_LIVE_NETWORK=1` adds example.com and a Playwright download. Nothing else leaves the computer.
- The real Claude Code 2.1.358 and Codex 0.180.0 programs start inside. Only `--version` and `--help` ran.
- **Still open:** a sign-in and a prompt with a real client, Debian's own kernel in a VM, a computer without
  NVIDIA and the AppArmor setting switched off.

## Packaging and upgrades

Add `bubblewrap`, `passt` and `fuse2fs` to `control.in`. Ship the helper in `a5os-apps` beside `agent-mcp`
and link `agent-sandbox` to the dispatcher. No setuid file, AppArmor profile, system service or
maintainer script is needed. Existing workspaces are never converted. The helper refuses newer
policy versions, and package removal leaves `~/Agents/sandboxes`.

## Delivery

Steps 2 to 10 are done.

1. Give today's `agent-chromium` a private `HOME`. The dispatcher keeps profiles, the screenshot
   and their cleanup under the real one, so move those paths in the same change and test
   `agent-browser` and `agent-playwright`. Useful by itself.
2. Policy types, path checks and `bwrap` arguments. Declare `bubblewrap`.
3. `agent-start --sandbox --network offline`: door, tmux, filter, probe and `show`.
4. Git copy, `export`, `put` and `remove`.
5. `hosts` network with `allow` and `deny`.
6. `login`, catalog support, `once`, the `state` operation and first-start registration.
7. Private desktop, `agent-screen` and `agent-view`.
8. Browser and Playwright.
9. Action socket, together with Design 1.
10. `full`, `--publish`, `--allow-local` and cache overlays.

**Default.** Sandboxing `agent-start` stays opt-in until steps 1–8 ship and A5OS's own checks
run inside or have a documented exception. Then sandbox **new** names by default, with `--no-sandbox` to
opt out. The [top bar](presence.md) shows which agents have full access.

## Open questions

| Question | Recommendation |
| --- | --- |
| Hide the token behind a proxy that adds it to requests? | Later. It prevents theft, not use, and needs client support |
| List allowed `/etc` files instead of hiding some? | No. Missing files break tools unpredictably |
| Add folders without a restart, or GPU access? | No. `put` covers single files, and GPU drivers are a large attack surface |
| Run Ask in a sandbox? | Yes, through `once` after step 6 and the sign-in row in Settings. It limits a client that ignores "without tools" in [Design 2](ask.md). The person signs in once more for it, and Settings must explain why |

## Contract changes

None. One clarification: the broker is the sole route to desktop **actions**. The sandbox also
has `/run/a5os/host`, the proxy and the door.
