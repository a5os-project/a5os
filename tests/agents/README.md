# Agent presence and prompt checks

```sh
cargo build --locked --manifest-path desktop/Cargo.toml -p a5os-broker
agent-job bash tests/agents/check.sh            # every case, at two sizes
agent-job bash tests/agents/check.sh prompt     # one case
AGENTS_SIZES=360x640 bash tests/agents/check.sh presence
agent-job /usr/bin/python3 -I tests/agents/state.py
agent-job bash tests/agents/control.sh
```

`check.sh` starts one private headless GNOME Shell per case and size, with a
temporary home, bus and runtime directory. Captures and logs go to
`dist/agents/`. A failed case also saves what was on the screen.

| Case | What it checks |
| --- | --- |
| `autohide` | Running workspaces let the top bar hide and waiting requests reveal it |
| `events` | Following the systemd manager, idle calls, lock and disable |
| `presence` | Menu, states, View, Take Control, Open Terminal and Stop |
| `reach` | What a row says about a sandbox, from good, damaged, newer and missing policies |
| `notices` | Notifications |
| `terminal` | Clients in ordinary terminals, with real windows |
| `prompt` | The dialog's focus, input rules, layout and timeouts |
| `focus` | The delay after Allow gets the focus, by keys, a screen reader or before a tap |
| `broker` | The caller, queue and refusal rules of `org.a5os.Agents.Prompt` |
| `pacing` | How many dialogs clients get in an hour, which lasts 24 seconds here |
| `pauses` | Growing pauses, one count per client, and a place in the queue for every workspace |
| `block` | Block This Workspace, its place in the dialog, and Unblock in the menu |
| `actions` | The built broker, `desktop.js` and the dialog together. Build `a5os-broker` first |

To add a case, create `cases/NAME.js` that exports `async function test()`.
Throw to fail. `support.js` has input, capture and waiting helpers. If the case
must replace a path in the extension, add `cases/NAME.sh`. It is sourced before
Shell starts and can edit the copy in `$extension`. Programs go into `$tmp/bin`.

`desktop.sh` is the bridge's own check, without the rest of the extension. `desktop.sh crash` types while the window for a crashed app opens. `desktop.sh typing`
types with real keys while an agent uses every action through the real broker, and fails if one
key arrives anywhere but in the person's window.
`state.py` starts disposable units in your real systemd user manager and stops
them. `control.sh` uses two private X displays. Neither touches the login
display.
