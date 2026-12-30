# Desktop action broker

`/usr/lib/a5os/actions` checks permissions and runs desktop actions for agents
and for plans approved in Lumen. D-Bus starts it through a systemd user unit,
and it exits after 30 seconds without a call. `agent-actions` is its MCP server.
The [design](../../docs/design/agents/actions.md) explains the interface, the
callers and what the permissions can and cannot protect.

- [`apps/actions`](https://github.com/a5os-project/a5os-apps/blob/main/actions) holds the catalog and all argument checks. The rule
  about who may use which action is `ActionId::allowed`.
- [`desktop.js`](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/desktop.js)
  gives the broker access to windows, Settings and apps. For an agent, nothing it opens takes the keyboard.
- [`a5os-recognize`](https://github.com/a5os-project/a5os-apps/blob/main/preview/src/bin/a5os-recognize.rs) reads the text on one page for
  `documents.recognize_text`. It installs as `/usr/lib/a5os/recognize` and runs each decoder in
  [a sandbox](https://github.com/a5os-project/a5os-apps/blob/main/preview/src/sandbox.rs).

```sh
cargo test --locked --manifest-path apps/Cargo.toml -p a5os-actions
cargo test --locked --manifest-path desktop/Cargo.toml -p a5os-broker
cargo build --locked --manifest-path desktop/Cargo.toml -p a5os-broker
cargo build --locked --manifest-path apps/Cargo.toml -p a5os-preview -p a5os-settings
bash desktop/broker/tests/session.sh
bash tests/agents/desktop.sh
```

`session.sh` runs the real broker and MCP server on private buses that cannot
start any service, with fake Shell, Files, systemd, Bluetooth and sound. Name one
or more of its checks to run only those, for example `session.sh files settings`. `desktop.sh` runs
the Shell bridge and the built Settings app in private headless Shells. Its second check, `desktop.sh typing`,
types with real keys while an agent uses every action.
