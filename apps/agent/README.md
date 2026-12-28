# A5OS desktop tools for MCP

The Rust process speaks newline-delimited JSON-RPC on standard input and
output. Enable it per client using the [installed workspace guide](../../packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md).
It does not register with clients automatically. Each instance chooses a
random workspace name and delegates to [the installed dispatcher](../../packages/a5os-desktop/usr/bin/a5os-agent).
Only screen actions allocate a desktop. The client cannot choose a display,
supply a shell command through the protocol or connect to a named workspace.
This helps prevent accidental cross-session input. All workspaces still have
the user's filesystem permissions.

The Rust helper ships in the native apps package. The desktop package supplies
the dispatcher, public command and runtime dependencies. From the project root:

```sh
cargo test --locked --manifest-path apps/Cargo.toml -p a5os-agent-mcp
cargo build --locked --release --manifest-path apps/Cargo.toml -p a5os-agent-mcp
bash tests/agent-defaults.sh
timeout 60 /usr/bin/python3 -I tests/agent-mcp.py
```

The last check requires the systemd user manager. It creates two disposable
workspaces, launches a test window in one, reads both window lists and checks
PNG capture and shutdown. With the TigerVNC packages available, the defaults
test also runs the viewer on a second private X server and tests pointer input
in both modes.
