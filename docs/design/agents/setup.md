# Setup

Status: every delivery step is built. This is design 6 of
[agents on the A5OS desktop](README.md).

## What a person sees

**Settings → AI** lists the supported clients. Choose **Install**, review one
dialog, sign in through the client's own page and turn on the connections you
want. Nobody looks up a version or pastes JSON. Every connection has a switch
that takes it out again. Nothing is installed, connected or chosen by default.

```text
AI
 Ask in Lumen                                                     [on ]
   Answer with                                        [ Not chosen     v ]
   Questions and the context you approve go to the provider you choose.

 Clients
   Claude Code   Ready  ·  2.1.352                                     v
     Private desktops     Test apps on a separate screen            [on ]
     This desktop         Find files and see open windows, with
                          your permission                           [off]
     Activity             Show running sessions in the top bar      [on ]
     Sandbox sign-in      Ready. Separate from your own sign-in [ Remove… ]
     Update to 2.1.358                                       [ Update… ]
     [ Open in Terminal ]   [ Sign Out… ]   [ Remove… ]
   Codex         Not installed                             [ Install… ]

 Permissions
   Claude Code   Search file names in Home    Allowed 12 Dec  [ Revoke ]
   Names are reported by each client. Revoking applies at once.

 Recent changes
   Claude Code   Dock moved from Left to Right         14:20  [ Undo ]
```

| State | Row text | Action |
| --- | --- | --- |
| Not installed | Not installed | **Install…** |
| Working | Downloading, Verifying or Finishing | **Cancel** |
| Installed, signed out | Sign in to use | **Sign In** opens the client in Ghostty |
| Signed in | Ready · version | The three connection switches |
| Update available | Ready · version | **Update…** inside the row |
| Managed elsewhere | Ready · version · Updates itself, or Updated by APT | No Update or Remove |
| Too old | Update needed for Lumen answers · version | **Update…**, or the vendor's own command to copy |
| Failed | One plain sentence naming the step. A failed update says so and explains inside the row | **Try Again** and **Copy Details** |

## What exists today

- [`agent-tools install NAME X.Y.Z`](../../../packages/a5os-desktop/usr/bin/a5os-agent) needs an
  exact version and runs `npm install --global` into `~/.local/share/a5os/agent-tools`, without
  checking signatures. Only workspaces and jobs have that directory on `PATH`.
- The [agent guide](../../../packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) asks people
  to paste JSON naming the server `a5os-screen`.
- A Settings page is a [route](https://github.com/a5os-project/a5os-apps/blob/main/actions/src/panels.rs) shared with Lumen plus a
  [section](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/main.rs). [Updates](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/system/updates.rs)
  keeps its panel across navigation, and its [switches](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/system/updates/subscription.rs)
  confirm first and go back if a change fails. This page follows both patterns.
- [Welcome](../../../packages/a5os-desktop/usr/share/a5os/welcome/welcome.py) lists AI apps under
  Accounts only when they are already installed.
- The [dictation indicator](../../../desktop/dictation/README.md) follows Myna's bus name.
  [No engine is bundled](../../../desktop/session/README.md).

Tests with Claude Code 2.1.358 and Codex 0.180.0 in temporary homes shaped the design:

| Finding | Consequence |
| --- | --- |
| `claude mcp add` refuses an existing name. `codex mcp add` silently replaces it | Read the entry first. Never add over a different one |
| By its help text, `claude mcp get` starts servers in trusted folders to check them | Run it from a new empty directory |
| Both plugin commands added and removed local hooks and kept other settings. Claude Code left two empty keys | Use a plugin for hooks. Never edit a client's file |
| `npm audit signatures` asks the registry again and never compares the answer with the installed files | Check the signatures over the hashes in the lockfile instead |
| Claude Code's install script ran offline after its signature was checked | Download, verify, then run scripts |

## Design

### Pieces

| Piece | Location |
| --- | --- |
| Client catalog, read by Settings and Lumen | `/usr/share/a5os/agents/clients.json` in `a5os-desktop` |
| Crate `a5os-clients`: catalog, detection, change plans and the Ask command, without GTK | `apps/clients` |
| Installer, the only code that downloads a client | `agent-tools` in the existing dispatcher, with `/usr/lib/a5os/agent-clients` for catalog clients |
| Check of the installed packages, and npm's public key | `/usr/lib/a5os/agent-signatures` and `/usr/share/a5os/agents/npm-keys.json` |
| Local marketplace `a5os` with one hooks plugin, `a5os-state` | `/usr/share/a5os/agents/plugins` |
| Page with route `ai` and alias `agents`, after Default Apps | `apps/settings/src/ai.rs` |

Catalog commands run as the user, so only the root-owned file is read. Each argument is one array
element and no shell is involved. An unknown catalog `version` disables the page with **Update A5OS
to use this page**.

### Schema `org.a5os.agents`

The path is `/org/a5os/agents/`. Other designs add their keys to this file.

| Key | Default | Meaning |
| --- | --- | --- |
| `ask-enabled` (`b`) | `true` | Whether `?` means Ask in Lumen. Off restores ordinary search |
| `default-client` (`s`) | `''` | Catalog ID that answers in Lumen. Empty or unknown means not chosen |

Installing or signing in never sets `default-client`, because it decides which company receives
questions. While it is empty, `?` in Lumen links to this page.

### Catalog

```json
{
  "version": 1,
  "servers": {
    "a5os-screen": ["/usr/bin/agent-mcp"],
    "a5os-actions": ["/usr/bin/agent-actions", "--client", "{id}"]
  },
  "clients": [{
    "id": "claude", "name": "Claude Code", "provider": "Anthropic",
    "program": "claude", "minimum": "2.1.352",
    "source": { "npm": "@anthropic-ai/claude-code", "channel": "stable", "scripts": true },
    "vendor": { "path": "~/.local/share/claude/versions", "update": ["update"] },
    "launch_env": { "DISABLE_AUTOUPDATER": "1" },
    "state": { "env": "CLAUDE_CONFIG_DIR", "paths": ["~/.claude", "~/.claude.json"] },
    "auth": { "login": ["auth", "login"], "logout": ["auth", "logout"],
              "status": ["auth", "status", "--json"], "signed_in": "/loggedIn" },
    "mcp": { "get": ["mcp", "get", "{server}"], "format": "claude-text",
             "add": ["mcp", "add", "--scope", "user", "--transport", "stdio", "{server}", "--", "{command}"],
             "remove": ["mcp", "remove", "--scope", "user", "{server}"] },
    "hooks": { "list": ["plugin", "list", "--json"],
               "add": [["plugin", "marketplace", "add", "{plugins}"],
                       ["plugin", "install", "--scope", "user", "a5os-state@a5os"]],
               "remove": [["plugin", "uninstall", "a5os-state@a5os"],
                          ["plugin", "marketplace", "remove", "a5os"]] },
    "ask": { "input": "stdin",
             "args": ["--print", "--safe-mode", "--tools", "", "--strict-mcp-config",
                      "--disable-slash-commands", "--no-session-persistence",
                      "--permission-prompts", "none", "--effort", "low",
                      "--system-prompt", "{instructions}", "--verbose",
                      "--output-format", "stream-json", "--json-schema", "{schema}"],
             "format": "claude-stream" },
    "sandbox": { "hosts": ["api.anthropic.com"], "args": [],
                 "login_hosts": ["claude.ai", "platform.claude.com"],
                 "credential": { "kind": "token", "login": ["setup-token"],
                                 "env": "CLAUDE_CODE_OAUTH_TOKEN" },
                 "revoke": { "how": "On claude.ai, open Settings → Account and …",
                             "page": "https://support.claude.com/…" } }
  }, {
    "id": "codex", "name": "Codex", "provider": "OpenAI",
    "program": "codex", "minimum": "0.180.0",
    "source": { "npm": "@openai/codex", "channel": "latest", "scripts": false },
    "vendor": { "path": "~/.codex/packages/standalone", "update": ["update"] },
    "state": { "env": "CODEX_HOME", "paths": ["~/.codex"] },
    "auth": { "login": ["login"], "logout": ["logout"], "status": ["login", "status"] },
    "mcp": { "get": ["mcp", "get", "{server}", "--json"], "format": "codex-json",
             "add": ["mcp", "add", "{server}", "--", "{command}"],
             "remove": ["mcp", "remove", "{server}"] },
    "hooks": { "list": ["plugin", "list", "--json"], "review": "/hooks",
               "add": [["plugin", "marketplace", "add", "{plugins}"],
                       ["plugin", "add", "a5os-state@a5os"]],
               "remove": [["plugin", "remove", "a5os-state@a5os"],
                          ["plugin", "marketplace", "remove", "a5os"]] },
    "ask": { "input": "stdin-with-instructions",
             "args": ["exec", "--ephemeral", "--ignore-user-config", "--ignore-rules",
                      "--skip-git-repo-check", "--sandbox", "danger-full-access", "--web-search", "disabled",
                      "--no-subagents", "--no-read-memories",
                      "--disable", "shell_tool", "--disable", "unified_exec",
                      "--output-schema", "{schema_file}", "--output-last-message", "{output_file}", "-"],
             "format": "codex-file" },
    "sandbox": { "hosts": ["chatgpt.com", "auth.openai.com", "api.openai.com"],
                 "login_hosts": ["auth.openai.com"],
                 "args": ["--sandbox", "danger-full-access", "--ask-for-approval", "on-request"],
                 "credential": { "kind": "file", "path": "auth.json", "login": ["login", "--device-auth"] },
                 "revoke": { "how": "On chatgpt.com, open Settings → Security and login → …",
                             "page": "https://help.openai.com/…" } }
  }]
}
```

`{command}` expands to the server's whole argument list. `vendor` names the folder of the vendor's own
installer and the command that updates that copy. `state` names the client's own folders. Dialogs
show them as the configuration path, and the [sandbox](sandbox.md#sign-in) never mounts them. `sandbox`
holds the model hosts, the separate sign-in and the options that turn off a client's own command sandbox,
which cannot start inside ours. Its `args` are for interactive workspaces and are never combined with
`ask`, because `codex exec` rejects a repeated `--sandbox` and has no `--ask-for-approval`. The `ask`
options run only inside our sandbox, which is why they turn Codex's own one off. Claude Code's hosts come from its network guide. Codex's are assumptions. Streamed output lets Lumen see which tools Claude Code loaded and
stop it if there are any. The `ask` options were checked only against `--help`, never run. Claude Code
2.1.352, the `stable` version on 29 December 2026, lists every one of them. Reading, adding and removing
both servers was tested with 2.1.352 and with Codex 0.180.0 in temporary homes.

**Detection** searches in the order of the dispatcher's `headless` function, so Settings describes the
client a workspace would start. It then classifies the copy as managed by A5OS, the vendor's
installer, APT or other. All can be connected. Only managed copies offer **Update** and **Remove**.

**Ask** runs only in the [sandbox](sandbox.md), through `agent-sandbox once`, and sends the question on
standard input, which keeps it out of the process list. **Answer With** offers a client once its sandbox
sign-in is ready, whether or not the person's own is. A saved choice that cannot answer stays in the list
with the reason: not installed, no sandbox sign-in, a sign-in that could not be checked, too old, or no
sandbox on this computer. Without the sandbox, each client's **Sandbox Sign-In** row says so and names
the package. `--bare` ignores subscription sign-ins, so it does not fit.

**To add a client**, add an entry, a fixture and the maintainer check under [Tests](#tests). It needs its
own commands to sign in and to read, add and remove an MCP server. Omit `hooks` or `ask` if it has no
safe equivalent. `ask` needs `sandbox` as well. OpenCode is a likely next entry, since `agent-tools` already installs it.

### Install and update

1. **Install…** runs `agent-tools resolve claude`, which reads npm's small dist-tags document for the
   catalog's `channel` and prints an exact version. Codex publishes no `stable` tag, so it uses `latest`.
2. The dialog names the publisher, package, version and directory. It says that the client takes several
   hundred megabytes, is not part of A5OS and runs with the user's file access.
3. `agent-tools install claude 2.1.352` takes a lock and works in a staging directory. It downloads with
   `npm install --ignore-scripts --save-exact`, [checks what was installed](#check-the-installed-packages), runs
   `npm rebuild PACKAGE` only if `scripts` is true and compares `--version`. npm 11.16 refuses
   `--allow-scripts` in a project, so the staged `package.json` approves that one package in `allowScripts`.
4. It renames staging to `agent-tools/clients/claude/2.1.352` and atomically replaces the launcher in
   `agent-tools/bin`, which applies `launch_env`. The old version goes once no process runs from it.

A valid signature does not show that the publisher was safe. A5OS does not pin client versions, which would
go stale between releases. `minimum` is the oldest version checked against the catalog.

Opening the page checks for updates once per Settings process, and only for managed clients. There is no
timer, notification or automatic install. `DISABLE_AUTOUPDATER` stops a managed Claude Code from
replacing the verified copy by itself. Claude Code's signed APT repository is not used because it
installs for every account and needs an administrator. An existing APT copy updates through
Settings → Updates.

### Check the installed packages

npm signs `NAME@VERSION:HASH` for every package. An earlier version of the installer trusted `npm audit
signatures`, which asks the registry for each package once more and checks that second answer. It prints a
hash only for packages that fail, so there was nothing to compare. A registry that first served other files
and then the genuine record passed on npm 11 and 12, and its code ran.

[`agent-signatures`](../../../packages/a5os-desktop/usr/lib/a5os/agent-signatures) checks the files that are
here, before any script runs:

1. It takes the name, version and hash of each package on disk from `package-lock.json`. npm has already
   compared the files with that hash. A missing hash, a list of hashes or anything but SHA-512 fails.
2. It fetches each package's signatures with `npm view`, which uses the person's registry and proxy. They
   need no trust, because `openssl` checks them over the hash from step 1 with a key that A5OS ships.
3. It requires that a checked package asks for each of the others in its own `package.json`, under that name
   and version. npm takes this list from the registry, and it is not signed. Without this step a registry
   could put somebody else's signed package in the place of the client's program.

Anything unexpected fails, including a dependency that is bundled, linked or from outside a registry. Both
clients have only exact dependencies, their programs for each platform. For a range, the registry still
chooses the version.

**The key** is in `npm-keys.json`, in the format that npm serves. Only a new version of `a5os-desktop` changes
it, so its trust comes from the signed A5OS archive and not from the registry. It was compared on 30 December
2026 with two sources: npm's own address and the copy in Sigstore's repository, which npm itself uses. The key
that npm retired in January 2025 is left out. Packages signed only with that one do not install, because their
age could not be proven.

When npm changes its key, installs stop with **npm signed Claude Code with a new key. Update A5OS, then try
again.** Installed clients keep working. A maintainer then compares both sources and ships the new key beside
the old one until neither client needs it:

```sh
curl -s https://registry.npmjs.org/-/npm/v1/keys | jq '{keys: [.keys[] | select(.expires == null)]}'
tuf=https://tuf-repo-cdn.sigstore.dev
get() { curl -s "$tuf/$1" | jq -r ".signed.$2"; }
snapshot=$(get timestamp.json 'meta["snapshot.json"].version')
list=$(get "$snapshot.snapshot.json" 'meta["registry.npmjs.org.json"].version')
hash=$(get "$list.registry.npmjs.org.json" 'targets["registry.npmjs.org/keys.json"].hashes.sha256')
curl -s "$tuf/targets/registry.npmjs.org/$hash.keys.json" | jq '.keys[] | {keyId, publicKey}'
```

`curl` does not check Sigstore's own signatures. `npm audit signatures` in any project does.

### Sign in

**Sign In** opens the client's login command in Ghostty, as Welcome does for GitHub. The client opens the
browser and stores the credential. When the terminal closes, Settings runs the status command, reads the
exit code and the `signed_in` field and discards the rest. It never opens a credential file, asks for a
key or shows an account name.

**Sandbox sign-in** opens `agent-sandbox login CLIENT` in Ghostty. The row explains that answers in Lumen
and sandboxed workspaces need it, and that neither sees the person's own sign-in. Its state comes from
the words that `agent-sandbox login --status CLIENT` prints, separately from the client's own state.

**Removing the sandbox sign-in** runs `agent-sandbox logout CLIENT` and then reads the state again. Only a
sign-in that is gone counts as removed, whatever the exit code says. The dialog says in plain words what
this does not do: running workspaces keep their copy until they stop, and a copied token keeps working
until it is revoked at the provider. `revoke` in the catalog holds the steps and the provider's own help
page.

- **Sign Out…** leaves it alone and says so, because it belongs to another place.
- **Remove…** for a client offers to remove it as well, checked by default. The client goes first. If it
  cannot be removed, its sign-in stays too.
- **A client that is gone** can leave a sign-in behind. It then has a row of its own with **Remove…**.

| Provider | What ends the sign-in, checked on 30 December 2026 |
| --- | --- |
| Anthropic | **Log out of all devices** covers `setup-token` tokens, [by its help page](https://support.claude.com/en/articles/10310342-how-do-i-log-out-of-all-active-sessions). One entry can go under Settings → Claude Code, but the page does not say whether these tokens are listed there |
| OpenAI | Its list of active sessions [leaves out Codex CLI](https://help.openai.com/en/articles/20001257-managing-active-sessions-in-chatgpt). Whether **Log out of all devices** ends a Codex sign-in is not documented, and the dialog says so. `codex logout` asks OpenAI to revoke the token it finds. `agent-sandbox logout` deletes only the file |

### Connect and disconnect

- **Read** the current entry. A match is on, including one pasted from the guide. A missing entry is off.
  Anything else shows **Changed outside Settings**, disables the switch and offers the command to copy.
- **Confirm** in a dialog with the exact command, the configuration path and what the connection can
  reach. Cancel has initial focus. **This desktop** adds: "Permission prompts guard against mistakes. A
  client outside a sandbox can already use your files and session directly."
- **Verify** by reading again just before and just after the change.

Turning a switch off runs the removal command only while the entry still matches. Changes apply to new
client sessions. A connection stays hidden until its program is installed, so the page can ship before
`agent-actions` and `agent-state`.

**Activity** installs the hooks plugin. It calls `agent-state` when a prompt starts, a permission is
requested, a tool finishes, a turn stops and a session ends. Without the report after a tool, a session
would read *waiting* until the end of the turn, long after the person answered. [Presence](presence.md)
defines the state words. A repeated `working` must keep its first time, or the 60 second rule for *done*
would count from the last tool. Hooks have a two second timeout, print nothing and always exit 0, because
hook output can reach the model or block a turn.

Codex runs a hook only after the user approves it, so its row says **Approve in Codex with /hooks**. Both
clients call `/usr/share/a5os/agents/report`, which can change without a new approval. It adds `--client`
and `--name` outside a workspace and never reads the hook's input, which holds the prompt. The two clients
share one marketplace. Codex reads the marketplace file of Claude Code, and each has its own `plugin.json`.

### Permissions

The [broker](actions.md) stores grants. Settings calls `ListGrants`, `Revoke` and `RevokeAll` for one
client, and listens for `GrantsChanged`. A row shows the client label or workspace, action, scope and date.
**Revoke** needs no dialog, since it only removes access. It also cancels that client's running requests. If the broker
fails, the group says **Permissions are unavailable** instead of showing an empty list.

`--client claude` gives grants a stable label that matches the catalog. It does not prove identity.
Turning off **This desktop** also revokes that label's grants, and the dialog says so.

**Recent changes** lists `ListChanges` until logout, for agents and for plans approved in Lumen. **Undo**
is disabled with the broker's reason when the setting has changed since. The group is hidden while it is
empty.

### A model on this computer

Not in this design. A local server needs its own request, cancellation and reply handling in Lumen, and
nobody has checked which servers enforce a JSON Schema. Add it later as another catalog entry, limited to
loopback addresses and chosen by the person. A5OS will not download or recommend a model.

### Dictation

**Do not offer Myna yet.** As of 29 December 2026:

- Debian 14 has no package named `myna`, and its index lists no dictation application.
- [Myna](https://github.com/canonical/myna) and its speech models are snaps on the `edge` channel only.
  The project warns of major breaking changes before a stable release.
- Its PPA is for Ubuntu, and `myna-config` depends on `snapd`, which A5OS does not ship.

Show no dictation row, and keep the indicator for people who install a provider themselves. Reconsider when
a package reaches the Debian archive, runs without snapd and keeps the D-Bus interface the indicator uses.
Do not build an A5OS engine meanwhile.

### Welcome

No change. People reach this page from Settings search, `?` in Lumen or the agent guide.

## Failure and cancellation

| Case | Result |
| --- | --- |
| Offline or registry error | Installed clients keep working. The row says the version could not be checked |
| Signature missing, invalid or for other files, including on a private registry | Delete staging, keep the current version, offer no way to continue |
| Signed with a key that A5OS does not know | The same, and say that A5OS needs an update |
| Cancel, or Settings closes or crashes during an install | Stop the process group and delete staging. The kernel signals the installer when Settings goes away. The next run removes leftovers |
| Another install is running | Fail at once and say so |
| The client is running | An update keeps the old version until a later update. **Remove** asks to close the client first |
| Sign-in terminal closed early | Stay at **Sign in to use** |
| The keyring refuses to delete the sandbox sign-in | Say that it may still be there and keep showing it. A client removed in the same step stays removed |
| Client command hangs | Stop it after 10 seconds and show **Did not respond** |
| Second plugin command fails | Remove the marketplace that the first one added |
| Client output no longer parses | Show **Could not read this connection** and change nothing |

## Privacy and security

- The only automatic request is the npm version check for managed clients. It sends the package name.
- The page never calls a connection or a permission prompt a security boundary.
- **Copy Details** holds the step, exit code and version. It omits client output, which can contain account details.
- Settings does not see `CLAUDE_CONFIG_DIR` or `CODEX_HOME` set only in a shell profile. The configuration
  path in each dialog makes that visible.

## Tests

All automated tests use fake clients, a temporary home and a private bus.

- `cargo test -p a5os-clients`: both entries, every state, argument expansion and changed entries.
- [`agent-tools.sh`](../../../tests/agent-tools.sh): a fake `npm` covers version lookup, bad and unreadable
  signatures, a version mismatch, cancellation, the lock, a running session, removal and upgrades from
  the `--global` layout.
- [`agent-registry.py`](../../../tests/agent-registry.py), started by the same script: the real npm installs from
  a registry on loopback that lies. It serves other files first, other files for one platform, two hashes, a
  stranger's signed package, an older program, foreign and missing signatures and false scripts. Name other
  copies of npm as arguments to compare versions.
- [`ai.sh`](https://github.com/a5os-project/a5os-apps/blob/main/settings/tests/ai.sh), a runner of its own beside
  [`services.sh`](https://github.com/a5os-project/a5os-apps/blob/main/settings/tests/services.sh): the real `agent-tools` with fake clients, npm,
  terminal and broker. Check every page state, that Cancel changes nothing and that a conflicting entry
  survives. Kill Settings during an install. Capture both widths in light, dark and high contrast.
- [`search-v1.tsv`](https://github.com/a5os-project/a5os-apps/blob/main/actions/tests/search-v1.tsv): rows for `ai`, `assistant`, `claude` and `codex`.
- [`agent-tools.sh`](../../../tests/agent-tools.sh) also runs every hook command against a fake `agent-state`,
  inside and outside a workspace, with a hanging reporter and after A5OS was removed.
- [`check.sh`](../../../tests/check.sh): confirm that package installation and removal write nothing to a home.
  Not written yet.
- A maintainer check before raising `minimum`: in a temporary home, compare every catalog option with the
  real client's `--help`, then add and remove each connection. It never signs in or sends a prompt.

## Packaging and upgrades

- `a5os-desktop` gains the catalog, plugin and schema. `a5os-apps` and `a5os-lumen` link the crate. `nodejs`
  and `npm` are already dependencies.
- `agent-tools install NAME X.Y.Z` keeps its syntax. `resolve` and `remove` are new. Tools outside the catalog
  keep the `--global` layout. A client in that layout keeps working and moves on its next update.
- Package scripts never touch a client, its configuration or a grant. Removing A5OS leaves connections to
  missing commands, so the removal guide should say to turn them off first.
- Codex ties approval to the hook's content. Keep the hook files stable to avoid repeat approvals, and
  change `report` instead.

## Delivery

1. Catalog, schema and `a5os-clients` with detection and tests.
2. Verified installs, `resolve` and `remove` in `agent-tools`.
3. The AI page with install, update, sign-in and removal.
4. The **Private desktops** switch, with the agent guide updated to match.
5. Ask command support in the crate and the **Answer with** choice, with [Ask](ask.md).
6. The **This desktop** switch and Permissions, after the [broker](actions.md).
7. The hooks plugin and **Activity** switch, after [`agent-state`](presence.md).
8. The **Sandbox sign-in** row, with [sandbox](sandbox.md) step 6.
9. **Recent changes** with Undo, with `settings.set` in the [broker](actions.md).
10. Codex answers in Lumen, after [Ask](ask.md) runs in the sandbox. Built. Both clients answer only there.

## Open questions

| Question | Recommendation |
| --- | --- |
| Does `--tools ""` still allow Claude Code's structured output? | The vendor's guide to scripted use does not say. Test with a real account before step 5. If not, parse and validate JSON text |
| Should opening the page contact npm? | Yes, for managed clients only. Otherwise nobody learns that an update exists |
| Should the catalog accept user entries? | Not at first. It would let any program that can write to the home directory choose commands Settings runs |
| May A5OS show client names and marks? | Use plain names and a generic icon until someone reviews the vendors' terms |
