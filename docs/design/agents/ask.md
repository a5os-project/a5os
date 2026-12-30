# Design 2: Ask from Lumen

Status: **implemented** under the [shared contracts](README.md#shared-contracts), except that
no real client has answered yet. [What one real reply confirms](#what-one-real-reply-confirms)
lists what is still assumed.

## What a person sees

Tap **Super**, type `? turn off Bluetooth and open my latest invoice` and press
**Enter**. Before that Enter, Lumen names the client and lists what it will send.
It then shows two steps, including the invoice it found on this computer.
**Down**, **Enter** runs both. **Esc** goes back at any point.

The model proposes. Lumen looks up files, windows and apps locally, the person
approves, and the [action broker](actions.md) runs the steps. File names found on the
computer never go to the model.

The first release has neither `files.open` nor `settings.set`. There the same
request offers **Open Bluetooth settings** and lists matching invoices as
ordinary file results. The full example needs both later actions.

## What existed before

- `search()` in [ui.rs](https://github.com/a5os-project/lumen/blob/main/crates/launcher/src/ui.rs) handles `/`, `>`
  and `clip:`. [Window search](https://github.com/a5os-project/lumen/blob/main/crates/search/src/windows.rs) handles
  `@`. `?` had no handler and fell through to app and window search.
- Logout, suspend and `>` open a review with Cancel selected. Down, Enter confirms.
- While `run_task` has a pending future, `activate` ignores Enter. Ask needs its
  own task slot so its Cancel row works.
- The [extension](https://github.com/a5os-project/lumen/blob/main/extension/extension.js) hands early text and Enter
  to GTK. `submit_ready` refuses a forwarded Enter for power and clipboard rows.
  Both text fields stopped at 256 characters.
- Losing focus dismisses Lumen and clears its text and window list. The process
  exits after two minutes hidden, unless it holds snippets or the clipboard.
- [File search](https://github.com/a5os-project/lumen/blob/main/crates/launcher/src/files.rs) shows six results.
  [Harbor](https://github.com/a5os-project/harbor/blob/main/src/desktop.rs) keeps at most 24 matches from a 450 ms
  walk and returns no modification time.

## The `?` prefix

`?` works as the first character on Start's home view. Inside a section such as
All Apps it stays filter text, and `what?` stays an ordinary search. The one loss
is finding a title that starts with `?`. Use `@ ?` for windows.

Typing after `?` starts no process and contacts nothing. Other queries pay one
character comparison. This design adds `ask-enabled` (boolean, default true) to the
`org.a5os.agents` schema. With it off, or without the schema, `?` behaves as it
does today. The switch sits in [Settings → AI](setup.md).

Both text fields grow to 1,000 characters. Ask refuses a request that reaches the
limit, since a cut sentence can reverse its meaning. The `>` limit stays 256.
When a client is set, a search with no match gains **Ask Claude Code** below Files
and Software. It fills in the prefix and sends nothing.

## States and keys

**Composing.** Enter on the first row sends. An Enter typed before Lumen appeared
stops here, because the person has not seen the **Sends** line yet.

```text
 ? turn off Bluetooth and open my latest invoice   ×
 ▸ Ask Claude Code                         Anthropic
   Add current window                            Off
   Add clipboard text                            Off
 Sends your request and a list of 7 desktop actions.
 Claude Code may add details about itself and this system.
```

**Waiting.** The text locks so the plan always matches it. Esc or Enter cancels
and returns to composing with the text intact.

```text
 ◌ Asking Claude Code…         This can take a minute
 ▸ Cancel                                         Esc
```

**Plan review.** Cancel is selected, so an accidental second Enter cancels. Four
steps and two choices fill Lumen's six visible rows.

```text
   1  Turn off Bluetooth            Changes a setting
   2  Open Invoice 1042.pdf
      ~/Documents/Billing · 18 Dec · newest of 5
 ▸ Cancel                                         Esc
   Run 2 steps
 Claude Code says: “This opens your newest invoice.”
```

Up reaches a step. Enter on a step with several matches lists them. Tab changes the
row's action to **Skip**, using Lumen's existing alternate action. Without other matches
Enter skips. The steps come before the model's words when space is short. A step with no
match reads **No file matches “invoice”** and is skipped. Step text comes from the
catalog. Model text appears only in an attributed block with a bar beside it.

**Running and partial failure.** Steps run in order and stop at the first failure.
Nothing is undone automatically.

```text
   ✓  Turn off Bluetooth                         Done
   ✕  Open Invoice 1042.pdf      File no longer exists
 ▸ Close                                          Esc
   Review remaining step
```

**Review remaining step** builds a new review, because an approval works once. It looks
files, windows and apps up again. While steps run, the row reads **Stop**. Stop and Esc
keep steps that have not started from starting. If a step opens a window, Lumen loses focus
and hides while the approved run finishes. A later failure sends a notification
without file names. If no step took focus, the finished list stays open.
Screen readers hear each state change.

| State | Message | First row |
| --- | --- | --- |
| No client chosen | Choose an AI client to use Ask. | Open Settings → AI |
| Client without Ask support | Claude Code cannot answer in Lumen. Choose another AI client. | Open Settings → AI |
| Client removed | Claude Code is not installed. | Open Settings → AI |
| Sandbox not installed | Ask needs the A5OS sandbox, which is not installed. Nothing was sent. | Open Settings → Updates |
| Sandbox signed out | Sign in once more to use Ask safely. Nothing was sent. | Open Settings → AI |
| Sandbox silent | The sandbox did not respond, so Claude Code was not asked. Nothing was sent. | Try again, Open Settings → AI |
| Sandbox sign-in unreadable | The sandbox could not check its sign-in for Claude Code. Nothing was sent. | Try again, Open Settings → AI |
| Sandbox ended without a reply | The sandbox stopped before Claude Code answered. Nothing was changed. | Try again, Open Settings → AI |
| Client gave up, also when its sandbox sign-in was revoked | Claude Code gave no answer. Nothing was changed. | Try again, Open Settings → AI |
| Offline | You are offline. Nothing was sent. | Try again |
| Timed out | No answer after 60 seconds. Nothing was changed. | Try again |
| Unusable reply | Claude Code's reply could not be used. Nothing was changed. | Try again |
| Broker or extension missing | Ask needs the A5OS desktop session. | Close |
| Extension older than Lumen | Sign out and back in to finish the update. | Close |

**Try again** returns to composing. Lumen never resends by itself. If the client gave up
with a message of its own, such as a used up quota, it follows as an attributed block. So do the
last words of the sandbox helper, which can repeat some of the client's.

**Too early and too often.** Enter does nothing in the first 0.4 seconds after the rows
changed, except on Cancel, because it was meant for the rows before. Holding Enter down counts
as one press. **Continue in Terminal** appears only below an answer and is never selected then,
since it hands the request to a client with the person's full access. It is never offered as a way
around a missing sandbox.

## Context

Nothing is attached by default, and an attachment lasts for one request.

| Item | How it is added | Limit |
| --- | --- | --- |
| Request | Typed | 1,000 characters |
| Action descriptions and allowed setting keys | Always, stated in **Sends** | Fixed by the catalog |
| Current window's app name and title | **Add current window** | 200 characters |
| Clipboard text | **Add clipboard text** | 4 KiB of plain text |

The current window is the first entry in the list the extension already sends. The
clipboard is read only when its row is activated, through
[`clips::read`](https://github.com/a5os-project/lumen/blob/main/crates/launcher/src/clips.rs), which rejects known
private markers. Added text appears in a scrollable preview before sending. Lumen drops
invisible and direction-changing characters from it, so the preview shows exactly what is sent.
Selected text, screenshots, file contents, installed apps and the window list are
not offered. Work that needs them belongs in a terminal or workspace.

## The plan

The reply must match one schema generated from the [catalog](actions.md). Ask
offers every initial action except `windows.list` and `documents.recognize_text`,
whose results would have to go back to the model.

```json
{
  "reply": "", "longer": false,
  "steps": [
    { "action": "settings.set", "arguments": { "key": "bluetooth.enabled", "value": false } },
    { "action": "files.open", "arguments": { "file": { "find": "invoice", "pick": "newest" } } }
  ]
}
```

A file, window or app argument is always a **lookup**. A literal path, URI or ID
fails validation. This also settles two-step requests: finding the invoice is part
of opening it, so no step waits for another and the model never needs the result. If
the first match is wrong, the person picks another from the list.

Lumen resolves lookups when the plan arrives, before review. Files go through
Harbor's new [`FileNames`](actions.md#windows-settings-and-files) method, windows
through the list in memory and apps through Lumen's app index. These results go only
to the person, so the broker and its grants are not involved. “Newest” means the newest
match Harbor returned, so the row says how many it compared, with a `+` if the search ran
out of time. A `files.search` step on its own lists five files that open or show in Files as
usual. Cancel is selected there too.

**What was shown is what runs.** `Describe` returns a token for the exact file it described, and
`RunReviewed` takes it back with the step. Lumen keeps the description that is on the screen and never
asks again when the person chooses Run. **Run** is not in the list while a step still reads **Checking…**,
for example after another match was picked, and appearing starts the 0.4 seconds in which Enter does
nothing. If the file is another one by then, the broker refuses it. Lumen shows its message, runs none of
the remaining steps and offers to ask again.

Lumen describes one step per `Describe` call. The broker refuses a whole plan for one bad
file, and a person should still see and correct the rest. A refused step shows the broker's
reason and is skipped.

Lumen validates again with `a5os-actions` whatever the client promised. An unknown
or `excluded` action, a bad argument, more than four steps or more than 64 KiB of
output rejects the whole plan. Dropping one step could change what the rest means.
So does a `files.search` beside other steps, because nothing could use its result.

`Reply` reads the output as it arrives, so a client that lists a tool is stopped before
the model has answered. Claude Code adds one tool of its own, `StructuredOutput`, which its
[documentation](https://code.claude.com/docs/en/agent-sdk/structured-outputs) describes. The
plan is only taken from the `structured_output` field of a result without `is_error`.

## Answers and longer tasks

With no steps, Lumen shows up to 1,200 characters under **Claude Code says**, with
**Copy answer** and **Continue in Terminal**. It strips control and
direction-changing characters and never renders markup or links.

`longer` means the request needs file contents, commands or many steps. Lumen then
offers **Continue in Terminal** instead of a plan.

It opens the client in Ghostty with the client's own permission prompts and the
person's full access, and says so. The typed request is passed as one literal argument,
without a shell or attachments. It starts with a space, so that a client does not read
`update` or `--help` as a command or an option. As with `>` commands, it is visible in the process list.

Lumen does not start a sandboxed workspace, because it cannot know which project to copy.
Run `agent-start NAME --sandbox` in the project instead.

## Client adapter

The shared crate [`a5os-clients`](setup.md#pieces) finds the client and expands its
command from the catalog. A new crate without GTK, `lumen/crates/ask`, holds the
schema, input, parser and validation. `ui/ask.rs` in the launcher holds the states.

```rust
pub struct Request { pub text: String, pub context: Vec<Context> }
pub enum Context { Window { app: String, title: String }, Text(String) }
pub struct Plan { pub reply: String, pub longer: bool, pub steps: Vec<Step> }
pub enum Step { Exact(a5os_actions::Step), Find(ActionId, Lookup) }
pub enum Lookup { File { find: String, pick: Pick }, Window(String), App(String) }

pub fn schema() -> serde_json::Value;
pub fn input(request: &Request) -> Vec<u8>;
impl Reply {
    pub fn new(format: AskFormat) -> Self;
    pub fn push(&mut self, chunk: &[u8]) -> Result<Option<Plan>, Failure>;
    pub fn finish(self) -> Result<Plan, Failure>;
}
```

Each request runs in a transient user service. Stopping the unit ends every child
process, and its time limit still applies if Lumen crashes.

```sh
systemd-run --user --pipe --quiet --collect --expand-environment=no \
  --unit=a5os-ask-UUID --description='A5OS Ask' -p RuntimeMaxSec=70 -p TimeoutStopSec=3 \
  -p MemoryMax=2G -p NoNewPrivileges=yes -p RuntimeDirectory=a5os-ask-UUID \
  --working-directory=/run/user/UID/a5os-ask-UUID \
  -- /usr/bin/agent-sandbox once claude --schema FILE --instructions FILE
```

The request and attachments go through standard input as JSON that marks
attachments as data. The two files are in the unit's runtime folder and hold only the
fixed schema and instructions. The unit stays out of
`a5osagents.slice`, whose low CPU weight would put a waiting person behind builds.
Cancel, dismissal, Ctrl+Q and the 60-second timeout all stop the unit, and late
output is discarded. Killing `systemd-run` does not end a unit that it has started, so Lumen
kills it first, which rules out a late start, and then runs `systemctl --user stop`. It does the
same after a complete reply, without waiting for the client to exit.

A client needs every capability below. The [client catalog](setup.md) records its
arguments, output format and sign-in check.

| Requirement | Claude Code 2.1.358 | Codex CLI 0.180.0 |
| --- | --- | --- |
| Few or no tools | `--tools ""`, with `--safe-mode` and `--strict-mcp-config` against hooks and MCP | Some remain |
| Output schema | `--json-schema` | `--output-schema FILE` |
| Request on standard input | Yes | Yes, with `-` |
| No saved session | `--no-session-persistence` | `--ephemeral` |

Both clients reject an unknown flag at startup, so an unsuitable version fails
closed without a separate probe. `--bare` is unsuitable because it ignores
subscription sign-in. With its shell, plugin, app and agent features turned
off, `codex debug prompt-input` still listed `apply_patch` and MCP resource tools
for Codex's default model.

**Only in the sandbox.** Ask has no other way to run a client. An earlier version ran Claude Code as
the person, with its tools off, when the sandbox was missing or signed out. That trusted the client to
keep a promise, and nobody was told. Now `/usr/lib/a5os/agent-sandbox` must be installed and
`agent-sandbox login --status CLIENT` must print **Ready**. Anything else, including a check that
fails or hangs, stops Ask before the request leaves Lumen and says why. `a5os-clients` cannot build a
command for another place.

The helper's [one-shot mode](sandbox.md#policy-and-commands) finds the client, adds the catalog's
options itself, reads the request from standard input and prints the reply. Leftover tools reach only an
empty directory. The sandbox has a sign-in of its own, which [Settings](setup.md#sign-in) offers. The
person's own makes no difference. Lumen checks that sign-in after Enter, since the check is a command.

## Running an approved plan

Opening a file takes focus from Lumen, so later per-step calls would fail the
broker's focus check. Lumen submits the approved list once.

| Needed from the broker | Behavior |
| --- | --- |
| `Describe` | Title, detail, tier, a token for the exact file and an optional warning for exact arguments, such as a Bluetooth keyboard that would disconnect. |
| `RunReviewed`, `Progress`, `Cancel` | Takes an ordered list of exact actions with the token of each file, checks each again, accepts the list once and reports each step. Cancel skips steps that have not started. |

Before it sends anything, Lumen asks `IsFocused` about itself. A plan that could never run
is not worth sending the person's words for.

The broker must ask Shell about its caller, so `lumen@local` gains
`IsFocused(s sender) → b` on `io.github.lumen.Windows`. It applies the current
`_focusedCaller` test to the bus name that called the broker. A locked screen, open
overview, missing extension or timeout means no. A window step passes the number from
Lumen's own window list.

## Privacy and security limits

- Lumen keeps the request, attachments, plan and reply in memory only. Dismissal
  clears them, except step titles while an approved run finishes. The idle exit
  waits for that run.
- The provider keeps what its account terms allow, and a client can write its own
  logs or telemetry. A5OS cannot promise that nothing is stored there.
- “No tools” is the client's promise. The sandbox is what limits a client that breaks it: it
  could still send the request to its model's hosts and use up the sandbox sign-in's quota. If its
  output lists a tool other than its schema helper, Lumen stops it and rejects the reply.
- **Continue in Terminal** is not Ask. It starts the client with the person's full access and says so.
- The focus check guards against mistakes. A hostile program running as the user
  could imitate Lumen, or change the same settings directly.
- Attached text can carry instructions. Its worst result is a plan the person can
  read and refuse, limited to catalog actions.

## Tests

- **Crate tests** in [`lumen/crates/ask`](https://github.com/a5os-project/lumen/blob/main/crates/ask) cover limits, literal paths,
  unknown and excluded actions, extra steps, hidden characters and cut-off JSON. `tests/run.rs`
  runs a mock sandbox helper through a recording `systemd-run` and checks that Cancel ends every child
  process. It also breaks the sandbox in every way above, beside working clients that are signed in as
  the person, and checks that no unit starts, nothing is sent and neither client runs. An ignored test
  uses real transient units.
- **[`lumen/tests/ask.sh`](https://github.com/a5os-project/lumen/blob/main/tests/ask.sh)** drives every state with real keys on a
  private display, against a fake broker, Harbor and Shell. Its parts run at the same time, each
  in a bubblewrap sandbox without a network where only a scratch folder is writable. It checks
  that typing starts nothing, that standard input matches the **Sends** line, that arguments omit
  the request, that early, double and held Enter never send or approve, that focus loss and
  quitting stop the unit, and that the test home gains no files. It reads the accessible names
  and announcements, and captures dark, high contrast, large text and 360 × 480.
- **[`lumen/tests/gnome/ask.sh`](https://github.com/a5os-project/lumen/blob/main/tests/gnome/ask.sh)** uses the
  [private Wayland session](https://github.com/a5os-project/lumen/blob/main/tests/gnome/README.md) with the real extension, broker
  and Shell bridge for a forwarded Enter, `IsFocused`, a setting, and a step that takes focus.
- `ask.sh idle` takes two minutes and checks that the idle exit waits for an approved run.
  `search_bench.py` compares ordinary search before and after.

No automated test uses a real account. A maintainer records one real reply by hand,
removes private data and keeps it as the parser fixture.

## What one real reply confirms

The fixture follows Claude Code's public documentation. One real request would confirm that:

- the `system/init` event comes before the result and lists only `StructuredOutput` with
  `--tools ""`, `--safe-mode` and `--json-schema` together,
- the plan arrives in `structured_output` of the `result` event, with `is_error` false,
- the schema is accepted, including `anyOf` and a `value` with three types,
- the whole stream stays below 64 KiB, and the answer comes within 60 seconds,
- a client whose sandbox sign-in was revoked says so in the `result` event, and
- the reply is useful at low effort.

For Codex, one request through the sandbox would confirm the last-message file, the same schema
and the model hosts.

## Packaging and upgrades

`a5os-lumen` gains the crate, `serde_json` and path dependencies on `apps/actions` and
`apps/clients`. No client becomes a package dependency. After an upgrade the old extension
stays loaded until the next sign-in, so `IsFocused` is missing and Lumen asks the
person to sign out and back in. Standalone Lumen never shows Ask.

## Delivery

1. Add the `lumen-ask` crate with schema, parser, validation and fixtures.
2. Add the runner, Claude Code adapter, mock client and cancellation tests.
3. Add `?`, composing, waiting, the failure states and plain answers.
4. Add `IsFocused`, plan review and file rows with `settings.open` and `windows.focus`.
5. Add `files.open`, `settings.set`, progress and partial failure once the broker
   supports them. This completes the running example.
6. Run the client through `agent-sandbox once`, after [setup](setup.md#delivery) step 8. Since
   30 December 2026 this is the only way.
7. Add the search-miss row, user guide and screenshots.

## Open questions

| Question | Recommendation |
| --- | --- |
| Support Codex with its remaining tools in its own read-only sandbox? | No. That mode can still read the person's files. Wait for the one-shot sandbox. |
| Keep waiting after Lumen loses focus? | No. Cancel, as file search does. Revisit if real waits often exceed ten seconds. |
| Restore the request after an accidental dismissal? | No. Lumen's promise to keep no typed text is worth more. |
| Is low effort good enough for plans? | Start there and leave the model to the user. Compare plan quality by hand before release. |
