#!/usr/bin/env bash
# Client installs with a fake npm in a temporary home. No network, no real client.
set -euo pipefail
cd "$(dirname "$0")/.."
installer=packages/a5os-desktop/usr/lib/a5os/agent-clients
shellcheck packages/a5os-desktop/usr/bin/a5os-agent "$installer" tests/agent-tools.sh apps/clients/tests/{fake-client,fake-npm,stage-installer}
tmp=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf -- "$tmp"' EXIT
trap 'echo "Failed at line $LINENO" >&2' ERR
# A registry that lies, with the real npm. It needs the caller's own PATH.
/usr/bin/python3 -I tests/agent-registry.py > "$tmp/registry" 2>&1 &
registry=$!
export HOME="$tmp/home with space" FAKE="$tmp/npm" PATH="$tmp/fake:/usr/bin:/bin"
mkdir -p "$HOME" "$FAKE" "$tmp/fake"
tools=$HOME/.local/share/a5os/agent-tools
apps/clients/tests/stage-installer "$tmp/stage" "$FAKE/key.pem"
bin=$tmp/stage/bin
ln -s "$PWD/apps/clients/tests/fake-npm" "$tmp/fake/npm"
clean() { rm -f "$FAKE"/{signature,slow,reports}; }
fails() {
    local expected=$1 code=0
    shift
    "$@" > "$tmp/out" 2> "$tmp/err" || code=$?
    if [[ $code != "$expected" ]]; then echo "Expected exit $expected, got $code: $*" >&2; cat "$tmp/err" >&2; exit 1; fi
}
no_staging() { [[ -z $(find "$tools" -name 'staging.*' -o -name 'old.*') ]]; }
nothing() { [[ -z $(find "$tools/bin" "$tools/clients" -mindepth 1) ]]; }

fails 69 "$bin/agent-tools" resolve claude
printf 'latest: 2.1.358\nstable: 2.1.352\n' > "$FAKE/tags"
[[ $("$bin/agent-tools" resolve claude) == 2.1.352 ]]
[[ $("$bin/agent-tools" resolve codex) == 2.1.358 ]]
echo 'latest: 1.0.0-beta' > "$FAKE/tags"
fails 69 "$bin/agent-tools" resolve codex
[[ ! -e $tools ]]
fails 1 "$bin/agent-tools" resolve opencode
fails 1 "$bin/agent-tools" remove '../x'
fails 1 "$bin/agent-tools" install claude latest

# Nothing but a signature over the installed hash may install anything.
for client in claude codex; do
    for signature in none:65 garbage:65 other:65 unknown:78 offline:69; do
        clean
        echo "${signature%:*}" > "$FAKE/signature"
        fails "${signature#*:}" "$bin/agent-tools" install "$client" 2.1.352
        nothing
    done
done
if grep -q '^rebuild' "$FAKE/log"; then echo 'A script ran before verification' >&2; exit 1; fi

clean
"$bin/agent-tools" install codex 0.180.0 > "$tmp/out"
[[ $(cut -d' ' -f1 "$tmp/out" | tr '\n' ' ') == 'Downloading Verifying Finishing Installed ' ]]
[[ $("$tools/bin/codex" exec 'a b') == '0.180.0 (unset) exec a b' ]]
if grep -q '^rebuild' "$FAKE/log"; then echo 'Codex needs no script' >&2; exit 1; fi
"$bin/agent-tools" install claude 2.1.352 > "$tmp/out"
# The managed copy must not replace itself.
[[ $("$tools/bin/claude") == '2.1.352 (1)' ]]
[[ ! -e $tools/clients/claude/2.1.352/cache ]]
no_staging
"$bin/agent-tools" > "$tmp/out"
grep -Fq "$tools/bin/claude" "$tmp/out"

# Failed updates keep the working version.
echo 2.1.351 > "$FAKE/reports"
fails 1 "$bin/agent-tools" install claude 2.1.358
clean
echo other > "$FAKE/signature"
fails 65 "$bin/agent-tools" install claude 2.1.358
clean
[[ $("$tools/bin/claude") == '2.1.352 (1)' && ! -e $tools/clients/claude/2.1.358 ]]
no_staging

# Cancel while npm has a helper running. A second install must not wait.
touch "$FAKE/slow"
"$bin/agent-tools" install claude 2.1.358 >/dev/null 2>&1 &
install=$!
for ((i=0; i<100; i++)); do [[ ! -s $FAKE/helper ]] || break; sleep .05; done
helper=$(<"$FAKE/helper")
kill -0 "$helper"
fails 75 "$bin/agent-tools" install codex 0.181.0
fails 75 "$bin/agent-tools" remove codex
kill -TERM "$install"
code=0
wait "$install" || code=$?
[[ $code == 143 ]]
if kill -0 "$helper" 2>/dev/null; then echo 'The npm helper survived' >&2; exit 1; fi
no_staging
clean
# A killed install cannot clean up. The next one does.
mkdir "$tools/clients/claude/staging.old"

# Keep a version that is running, then drop it.
cp /bin/bash "$tools/clients/claude/2.1.352/native"
coproc "$tools/clients/claude/2.1.352/native" -c 'read -r'
session=$!
fails 75 "$bin/agent-tools" remove claude
"$bin/agent-tools" install claude 2.1.358 >/dev/null
[[ $("$tools/bin/claude") == '2.1.358 (1)' && -d $tools/clients/claude/2.1.352 ]]
no_staging
kill "$session"
wait "$session" || true
"$bin/agent-tools" install claude 2.1.358 >/dev/null
[[ $("$tools/bin/claude") == '2.1.358 (1)' && ! -e $tools/clients/claude/2.1.352 ]]
no_staging

# Move from the layout of earlier releases without touching other tools.
"$bin/agent-tools" remove codex
[[ ! -e $tools/bin/codex && ! -e $tools/clients/codex ]]
fails 1 "$bin/agent-tools" remove codex
mkdir -p "$tools/lib/node_modules/@openai/codex" "$tools/lib/node_modules/opencode-ai"
echo old > "$tools/lib/node_modules/@openai/codex/codex.js"
ln -s ../lib/node_modules/@openai/codex/codex.js "$tools/bin/codex"
"$bin/agent-tools" install codex 0.181.0 >/dev/null
[[ $("$tools/bin/codex") == '0.181.0 (unset)' && ! -L $tools/bin/codex ]]
[[ ! -e $tools/lib/node_modules/@openai/codex && -d $tools/lib/node_modules/opencode-ai ]]
"$bin/agent-tools" remove claude
[[ ! -e $tools/bin/claude && -x $tools/bin/codex ]]

# Run every hook as a client would, with a prompt on standard input.
agents=$PWD/packages/a5os-desktop/usr/share/a5os/agents
shellcheck "$agents/report"
usr=$tmp/usr
mkdir -p "$usr/bin" "$usr/share/a5os/agents"
cp "$agents/report" "$usr/share/a5os/agents/"
cat > "$usr/bin/agent-state" <<'STUB'
#!/bin/bash
[[ -z $(cat) ]] || echo 'read the prompt' >> "$FAKE/states"
echo "$*" >> "$FAKE/states"
echo 'visible to the model'
echo 'an error' >&2
if [[ -e $FAKE/hang ]]; then sleep 30; fi
exit 1
STUB
chmod +x "$usr/bin/agent-state"
hook() {
    local out
    out=$(echo '{"prompt": "secret"}' | sh -c "${1//\/usr\/share/$usr/share}" 2>&1)
    [[ -z $out ]]
}
unset AGENT_WORKSPACE
for client in claude:'Claude Code' codex:Codex; do
    plugin=$agents/plugins/a5os-state
    hooks=$plugin/$(jq -er .hooks "$plugin/.${client%%:*}-plugin/plugin.json")
    jq -e '[.hooks[][].hooks[] | .timeout == 2 and .type == "command"] | all' "$hooks" >/dev/null
    for pair in UserPromptSubmit:working PermissionRequest:waiting PostToolUse:working Stop:done SessionEnd:clear; do
        command=$(jq -er ".hooks.${pair%:*}[0].hooks[0].command" "$hooks")
        rm -f "$FAKE/states"
        hook "$command"
        [[ $(<"$FAKE/states") =~ ^${pair#*:}\ --client\ [0-9]+\ --name\ ${client#*:}$ ]]
        rm "$FAKE/states"
        AGENT_WORKSPACE=ui-tests hook "$command"
        [[ $(<"$FAKE/states") == "${pair#*:}" ]]
    done
done
# Name the client, not the shell that runs the hook.
sh -c "sh '$usr/share/a5os/agents/report' done \"\$PPID\" Test 2>/dev/null || true"
grep -Fxq "done --client $$ --name Test" "$FAKE/states"
touch "$FAKE/hang"
SECONDS=0
hook "$command"
(( SECONDS <= 3 ))
# A5OS was removed and the plugin is still there.
rm -r "$usr/share/a5os"
hook "$command"
jq -e '.name == "a5os" and .plugins[0].name == "a5os-state"' "$agents/plugins/.claude-plugin/marketplace.json" >/dev/null
if ! wait "$registry"; then cat "$tmp/registry" >&2; exit 1; fi
cat "$tmp/registry"
echo 'Agent tools passed.'
