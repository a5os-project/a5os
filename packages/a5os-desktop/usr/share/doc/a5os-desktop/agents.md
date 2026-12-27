# A5OS agent workspaces

A5OS includes these helpers by default. They run as the signed-in user. Start by
checking the repository root, branch, project instructions, local changes,
available space and job pressure.

```sh
git status --short --branch
agent-doctor
agent-status
```

## Parallel development

Give each task a unique name. From an existing repository, create a separate
Git worktree for concurrent work.

```sh
tree=$(agent-worktree index-tests)
cd "$tree"
agent-job cargo test --locked
```

The new branch is `agent/index-tests` at HEAD. The checkout under
`~/Projects/worktrees` excludes uncommitted changes. Keep your work there and
review it before integrating. Leave other people's worktrees alone.

`agent-job` passes your command, working directory and arguments to a
lower-priority systemd user scope. The shared `a5osagents.slice` uses CPU and
I/O weights of 25 and a soft memory threshold of 60%. Without a user manager
the command still runs with lower CPU priority. If builds hit memory
pressure, try fewer jobs, for example `agent-job cargo build -j2`.
Use `agent-job agent-run COMMAND` when a long task needs to inhibit sleep.
The inhibitor ends with that command. Normal sleep policy stays intact.

## Persistent terminals and private screens

```sh
agent-start cli-tests --detach
agent-desktop ui-tests --detach
tmux -L a5os-ui-tests send-keys -t work 'xdotool getdisplaygeometry' Enter
tmux -L a5os-ui-tests capture-pane -pt work
agent-attach ui-tests
```

Detach with Ctrl+B then D. A session uses its own tmux socket and D-Bus
session. Terminals start headless. Desktop sessions use a 1920 × 1080 Xvfb
screen and Openbox, with 6 GiB of RAM and 1 GiB of swap as per-session
ceilings. Use `xdotool` or `magick import -window root screen.png` inside
your own virtual desktop only. A workspace survives terminal closure.
Logout, shutdown or restart can end it. Use `agent-list` and stop your
finished sessions explicitly.

```sh
agent-stop cli-tests
agent-stop ui-tests
agent-clean
```

The disk report is read-only. Settings, data and caches under
`~/Agents/workspaces/NAME` persist across starts. A workspace shares your
Unix account, home directory and network access. Use a disposable VM or a
separate account for untrusted software. Existing personal tools in
`~/.local/bin` can override a packaged helper. Use `/usr/bin/a5os-agent desktop
NAME --detach` or the corresponding absolute command to select A5OS explicitly.

## Browser checks

Bind a development server to loopback. After it starts, run
`agent-browser http://127.0.0.1:3000/`. Chromium runs headless with sandboxing
enabled and a temporary profile below `~/snap/chromium/common/p2-agents`.
The command prints the PNG path under `~/Agents/screenshots`. It discards the
profile on exit. A screenshot cannot verify interactive behavior. Exercise
the affected controls in a dedicated test profile and inspect the results.
Keep personal profiles, sign-ins, clipboard contents and the physical display
out of tests. The browser command requires the Chromium Snap installed by
the A5OS transformation.

## System defaults

At boot, `a5os-agent-limits.service` raises lower limits to 1,048,576 file
watches, 1,024 inotify instances and 1,048,576 memory mappings. Larger host
values are preserved. No kernel changes run during package installation in
an image or container. To keep locally managed values, administrators can
mask the service before boot. Jobs and workspace servers raise their own soft
open-file limit up to 65,536 when the account hard limit permits it.

The implementation adapts the private display, headless shell, watcher,
resource control and troubleshooting ideas in
[pingdotgg/t3os](https://github.com/pingdotgg/t3os/tree/d40d76f0d684dceb67251a382da00bfffab57d78)
and the existing A5OS P2 workflow for Ubuntu Desktop. A5OS keeps normal
administrator authorization, AppArmor, Chromium sandboxing and the local
login flow. No remote viewer, passwordless sudo, unattended agent sign-ins
or telemetry are enabled by these tools.
