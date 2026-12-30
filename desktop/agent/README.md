# A5OS desktop tools for MCP

The Rust process speaks newline-delimited JSON-RPC on standard input and
output. Enable it per client using the [installed workspace guide](../../packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md).
It does not register with clients automatically. Each instance chooses a
random workspace name and delegates to [the installed dispatcher](../../packages/a5os-desktop/usr/bin/a5os-agent).
Any tool call allocates a desktop. The client cannot choose a display,
supply a shell command through the protocol or connect to a named workspace.
This helps prevent accidental cross-session input. All workspaces still have
the user's filesystem permissions.

| Module | Responsibility |
| --- | --- |
| `main` | Requests, tool schemas and argument checks |
| `wake` | Waiting for desktop events, cancellation and the end of input |
| `desktop` | Dispatcher calls, which do all X11 work, and the control lock |
| `atspi` | Plain D-Bus calls to the private accessibility bus |
| `tree` | Short text, refs and changes, without a bus |
| `act`, `launch` | The interface tools and launcher files |

[Design 5](../../docs/design/agents/perception.md) explains the choices, including why
a control without a press action gets keyboard focus instead of a click.

The Rust helper ships in the native apps package. The desktop package supplies
the dispatcher, public command and runtime dependencies. From the project root:

```sh
cargo test --locked --manifest-path desktop/Cargo.toml -p a5os-agent-mcp
cargo build --locked --release --manifest-path desktop/Cargo.toml -p a5os-agent-mcp
bash tests/agent-defaults.sh
timeout 60 /usr/bin/python3 -I tests/agent-mcp.py
```

The last check requires the systemd user manager. It opens a [test window](../../tests/agent-fixture.py)
in disposable workspaces and uses it through real MCP connections. Name checks to run only
those. `browser` needs the system Chromium Flatpak and `apps` the installed A5OS apps, so
both run only by name. With the TigerVNC packages available, the defaults
test also runs the viewer on a second private X server and tests pointer input
in both modes.
