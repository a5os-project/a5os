#!/usr/bin/env bash
set -euo pipefail
script_file=$(realpath "${BASH_SOURCE[0]}")
cd "$HOME"
# Standalone Ubuntu Desktop installer. Run with bash as your regular user.
# P2_X_POLICY=0 uses a window shortcut without changing Chromium policy.
# P2_EXTRAS=0 omits the optional GNOME extensions.
arch=$(dpkg --print-architecture)
. /etc/os-release
[[ $ID == ubuntu ]] || { echo "This script targets Ubuntu."; exit 2; }
has_nvidia() { grep -qsx 0x10de /sys/bus/pci/devices/*/vendor; }
export PATH="$HOME/.local/bin:$HOME/.local/agy/bin:$HOME/.agy/bin:$PATH"
fetch() {
  curl --proto '=https' --proto-redir '=https' --retry 3 -fsSL "$1" -o "$2"
}
install_app() {
  local asset url digest
  case "$1" in
    discord|spotify) snap list "$1" >/dev/null 2>&1 || sudo snap install "$1" ;;
    claude-desktop)
      fetch https://downloads.claude.ai/claude-desktop/key.asc "$tmp/key.asc" &&
      sudo install -m644 "$tmp/key.asc" /usr/share/keyrings/claude-desktop-archive-keyring.asc &&
      echo 'deb [signed-by=/usr/share/keyrings/claude-desktop-archive-keyring.asc] https://downloads.claude.ai/claude-desktop/apt/stable stable main' |
        sudo tee /etc/apt/sources.list.d/claude-desktop.list >/dev/null &&
      sudo apt-get -o APT::Update::Error-Mode=any update &&
      sudo apt-get --no-remove -y install claude-desktop ;;
    chatgpt)
      fetch https://persistent.oaistatic.com/codex-app-prod/linux/deb/latest/chatgpt_${arch}.deb "$tmp/chatgpt.deb" &&
      [[ $(dpkg-deb -f "$tmp/chatgpt.deb" Package) == chatgpt ]] &&
      sudo apt-get --no-remove -y install "$tmp/chatgpt.deb" ;;
    t3-nightly)
      local cpu='amd64|x64' pkg ver
      if [[ $arch == arm64 ]]; then cpu='arm64|aarch64'; fi
      fetch 'https://api.github.com/repos/pingdotgg/t3code/releases?per_page=50' "$tmp/releases" || return 1
      asset=$(jq -ec --arg cpu "$cpu" '
        first(sort_by(.published_at) | reverse[] |
          select(.draft == false and (.tag_name | test("nightly";"i"))) |
          .assets[] | select(.name | test("^T3.*nightly.*[-_]("+$cpu+")[.]deb$"; "i")))
        ' "$tmp/releases") || { echo "No T3 Nightly .deb for $arch"; return 1; }
      url=$(jq -er .browser_download_url <<<"$asset") &&
      digest=$(jq -er .digest <<<"$asset") &&
      [[ $url == https://github.com/pingdotgg/t3code/releases/download/* && $digest =~ ^sha256:[a-f0-9]{64}$ ]] &&
      fetch "$url" "$tmp/t3.deb" &&
      echo "${digest#sha256:}  $tmp/t3.deb" | sha256sum -c - &&
      pkg=$(dpkg-deb -f "$tmp/t3.deb" Package) &&
      ver=$(dpkg-deb -f "$tmp/t3.deb" Version) &&
      [[ $(dpkg-deb -f "$tmp/t3.deb" Architecture) == "$arch" && $pkg == t3* && $ver == *nightly* ]] || return 1
      echo "Installing T3 Code Nightly $ver ($pkg)"
      sudo apt-get --no-remove -y install "$tmp/t3.deb" || return 1
      [[ $(dpkg-query -W -f='${db:Status-Status} ${Version}' "$pkg") == "installed $ver" ]] || return 1
      if [[ $pkg != t3code && $(dpkg-query -W -f='${db:Status-Status}' t3code 2>/dev/null) == installed ]]; then
        if [[ ${P2_QUIET:-0} == 1 ]]; then
          echo "Stable T3 Code remains installed. Use --verbose t3-nightly to review removal."
        else
          sudo apt-get remove t3code || return 1
        fi
      fi
      echo "$pkg" > "$tmp/pkg"
      install -Dm644 "$tmp/pkg" "$HOME/.local/state/p2-setup/t3-package" ;;
    claude|agy)
      url=https://claude.ai/install.sh
      if [[ $1 == agy ]]; then url=https://antigravity.google/cli/install.sh; fi
      fetch "$url" "$tmp/$1.sh" && bash "$tmp/$1.sh" && "$1" --version ;;
  esac
}
desktop_packages=(file xdg-utils snapd gnome-shell-extension-manager python3-gi curl jq)
dock_id=dash-to-dock@micxgx.gmail.com
if [[ -x /usr/bin/a5os-dock && -f /usr/share/gnome-shell/extensions/dock@a5os/metadata.json ]]; then
  dock_id=dock@a5os
fi
jp_id=just-perfection-desktop@just-perfection
style_id=p2-desktop-style@local
install_style() {
  local dir="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$style_id"
  mkdir -p "$dir" || return 1
  printf '{"uuid":"%s","name":"P2 Desktop Style","description":"Translucent panel and quicker shell animations","shell-version":["%s"]}\n' "$style_id" "$1" > "$dir/metadata.json" || return 1
  cat > "$dir/extension.js" <<'JS' || return 1
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
export default class P2Style extends Extension {
    enable() {
        const settings = St.Settings.get();
        this.previous = settings.slow_down_factor;
        settings.slow_down_factor = 0.7;
    }
    disable() {
        const settings = St.Settings.get();
        if (Math.abs(settings.slow_down_factor - 0.7) < 0.001)
            settings.slow_down_factor = this.previous;
    }
}
JS
  echo '#panel { background-color: rgba(20, 20, 22, 0.88); }' > "$dir/stylesheet.css"
}
setup_browser() {
  local id=chromium_chromium.desktop mime
  snap list chromium >/dev/null 2>&1 || sudo snap install chromium || return 1
  [[ -f /var/lib/snapd/desktop/applications/$id ]] || return 1
  xdg-settings set default-web-browser "$id" || return 1
  for mime in x-scheme-handler/http x-scheme-handler/https text/html application/xhtml+xml; do
    xdg-mime default "$id" "$mime" || return 1
    [[ $(xdg-mime query default "$mime") == "$id" ]] || return 1
  done
}
files() {
  /usr/bin/python3 - "$(xdg-user-dir DESKTOP)" "$(xdg-user-dir DOCUMENTS)" <<'BOOKMARKS'
import os, sys
from pathlib import Path
from tempfile import NamedTemporaryFile

desktop, documents = map(Path, sys.argv[1:])
if not desktop.is_dir() or desktop == Path.home() or desktop == documents:
    sys.exit('Desktop directory unavailable. Bookmarks left unchanged.')
config = Path(os.environ.get('XDG_CONFIG_HOME') or Path.home()/'.config')
bookmarks = (config/'gtk-3.0'/'bookmarks').resolve()
bookmarks.parent.mkdir(parents=True, exist_ok=True)
original = bookmarks.read_text() if bookmarks.exists() else ''
lines = original.splitlines()
def matches(line, folder):
    return line.partition(' ')[0].rstrip('/') == folder.as_uri()
entry = next((line for line in lines if matches(line, desktop)), desktop.as_uri())
lines = [line for line in lines if not matches(line, desktop)]
index = next((i for i, line in enumerate(lines) if matches(line, documents)), None)
if index is None:
    index = 0
    if documents.is_dir() and documents != Path.home():
        lines.insert(index, documents.as_uri())
lines.insert(index, entry)
updated = '\n'.join(lines) + '\n'
if updated != original:
    with NamedTemporaryFile('w', dir=bookmarks.parent, delete=False) as tmp:
        tmp.write(updated)
    os.replace(tmp.name, bookmarks)
BOOKMARKS
}
dock() {
  /usr/bin/python3 - "${1:-apply}" <<'DOCK'
import sys
from pathlib import Path
from gi.repository import Gio, GLib
roots = [Path(p)/'applications' for p in [GLib.get_user_data_dir(), *GLib.get_system_data_dirs(), '/var/lib/snapd/desktop']]
groups = [
    ('chromium_chromium.desktop', 'chromium.desktop'),
    ('discord_discord.desktop', 'discord.desktop'),
    ('spotify_spotify.desktop', 'spotify.desktop'),
    ('t3code.desktop', 't3code-nightly.desktop'),
    ('p2-x.desktop',),
    ('org.gnome.Nautilus.desktop',),
    ('com.mitchellh.ghostty.desktop', 'org.gnome.Ptyxis.desktop', 'org.gnome.Terminal.desktop', 'gnome-terminal.desktop', 'org.gnome.Console.desktop'),
]
pins = []
for options in groups:
    match = next((name for name in options if any((root/name).is_file() for root in roots)), None)
    if match:
        pins.append(match)
    else:
        print('Launcher unavailable, skipping', options[0])
if not pins:
    sys.exit('No requested launchers found, keeping current favorites.')
shell = Gio.Settings.new('org.gnome.shell')
if sys.argv[1] == 'apply' and shell['favorite-apps'] != pins:
    shell['favorite-apps'] = pins
    Gio.Settings.sync()
if shell['favorite-apps'] != pins:
    sys.exit('Dock order differs from installer defaults.')
print('Dock order verified:', *pins)
DOCK
}
configure_desktop() {
  /usr/bin/python3 - "$dock_id" "$jp_id" "$style_id" <<'PY'
import sys, os
from gi.repository import Gio, GLib
shell = Gio.Settings.new('org.gnome.shell')
dock = Gio.Settings.new('org.gnome.shell.extensions.dash-to-dock')
wanted = sys.argv[1:]
old = 'ubuntu-dock@ubuntu.com'
ui = Gio.Settings.new('org.gnome.desktop.interface')
ui['color-scheme'] = 'prefer-dark'
ui['enable-animations'] = True
if Gio.SettingsSchemaSource.get_default().lookup('org.gnome.shell.extensions.ding',True):
    Gio.Settings.new('org.gnome.shell.extensions.ding')['show-trash'] = False
Gio.Settings.new('org.gnome.desktop.a11y')['always-show-universal-access-status'] = False
for k,v in [('dash-max-icon-size',44),('click-action','minimize'),('show-mounts',False),('show-trash',False),('transparency-mode','FIXED'),('background-opacity',0.85),
            ('dock-position' ,'LEFT'),('extend-height',False),('dock-fixed',False),
            ('autohide',True),('intellihide',True),('intellihide-mode','ALL_WINDOWS')]:
    dock[k] = v
schemas = os.path.join(GLib.get_user_data_dir(),'gnome-shell','extensions',wanted[1],'schemas')
source = Gio.SettingsSchemaSource.new_from_directory(schemas,Gio.SettingsSchemaSource.get_default(),False)
schema = source.lookup('org.gnome.shell.extensions.just-perfection',False)
jp = Gio.Settings.new_full(schema,None,None)
# Activities also owns GNOME's workspace indicator.
if schema.has_key('accessibility-menu'):
    jp['accessibility-menu'] = False
shell['disabled-extensions'] = list(dict.fromkeys([x for x in shell['disabled-extensions'] if x not in wanted]+[old]))
shell['enabled-extensions'] = list(dict.fromkeys([x for x in shell['enabled-extensions'] if x != old]+wanted))
shell['disable-user-extensions'] = False
Gio.Settings.sync()
assert dock['dock-position']=='LEFT' and dock['intellihide'] and not dock['dock-fixed']
assert old in shell['disabled-extensions'] and set(wanted)<=set(shell['enabled-extensions'])
PY
}
verify_bundle() {
  /usr/bin/python3 - "$@" <<'PY'
import json,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    m=json.loads(z.read('metadata.json'))
    if m['uuid']!=sys.argv[2] or sys.argv[3] not in m['shell-version']:
        sys.exit('Extension incompatible with this GNOME version')
PY
}
x_app() {
  local data="${XDG_DATA_HOME:-$HOME/.local/share}" policy=/var/snap/chromium/current/policies/managed
  local icon=chromium_chromium
  mkdir -p "$data/applications" "$data/icons" "$lib"
  if fetch 'https://abs.twimg.com/responsive-web/client-web/icon-ios.77d25eba.png' "$run/x.png" &&
      [[ $(file -b --mime-type "$run/x.png") == image/png ]]; then
    install -m644 "$run/x.png" "$data/icons/p2-x.png"
    icon=$data/icons/p2-x.png
  fi
  cat > "$lib/x-launch" <<'LAUNCH'
#!/usr/bin/env bash
# Prefer Chromium's installed app ID when its desktop entry is available.
shopt -s nullglob
for f in "${XDG_DATA_HOME:-$HOME/.local/share}/applications/"chrome-*.desktop "$HOME"/snap/chromium/{common,current}/.local/share/applications/chrome-*.desktop; do
  if grep -qx 'Name=X' "$f" && [[ ${f##*/} =~ ^chrome-([a-p]{32})-Default.desktop$ ]]; then
    exec /snap/bin/chromium --app-id="${BASH_REMATCH[1]}"
  fi
done
exec /snap/bin/chromium --app=https://x.com/
LAUNCH
  chmod 755 "$lib/x-launch"
  cat > "$data/applications/p2-x.desktop" <<LAUNCH
[Desktop Entry]
Type=Application
Name=X
Comment=X in Chromium
Exec="$lib/x-launch"
Icon=$icon
Terminal=false
StartupWMClass=x.com
Categories=Network;
LAUNCH
  /usr/bin/python3 - <<'PY'
from gi.repository import Gio
shell=Gio.Settings.new('org.gnome.shell')
pins=shell['favorite-apps']
if 'p2-x.desktop' not in pins:
    pins.append('p2-x.desktop')
    shell['favorite-apps']=pins
Gio.Settings.sync()
PY
  if [[ ${P2_X_POLICY:-1} == 0 ]]; then echo 'X pinned in Chromium app-window mode only.'; return 0; fi
  if [[ ! -d /var/snap/chromium/current ]]; then echo 'Chromium snap unavailable for PWA policy'; return 1; fi
  local f
  for f in "$policy"/*.json; do
    [[ -f $f && ${f##*/} != p2-x.json ]] || continue
    if grep -q WebAppInstallForceList "$f"; then
      echo 'Existing Chromium app policy preserved. X pinned in app-window mode only.'
      return 0
    fi
  done
  echo '{"WebAppInstallForceList":[{"url":"https://x.com/","default_launch_container":"window","fallback_app_name":"X","create_desktop_shortcut":false}]}' > "$run/p2-x.json"
  sudo install -Dm644 "$run/p2-x.json" "$policy/p2-x.json" || return 1
  echo 'X policy installed for Chromium Snap. Reopen Chromium online to finish installing X.'
}
extra_extensions() (
  local major uuid path pk schema
  major=$(gnome-shell --version | awk '{print int($NF)}')
  local extras=()
  for pk in 1460 517 779 5940; do
    if ! fetch "https://extensions.gnome.org/extension-info/?pk=$pk&shell_version=$major" "$run/info-$pk"; then
      echo "Extension $pk download failed"; continue
    fi
    uuid=$(jq -er --argjson pk "$pk" 'select(.pk==$pk)|.uuid|select(test("^[a-zA-Z0-9._@-]+$"))' "$run/info-$pk") || continue
    path=$(jq -er '.download_url|select(startswith("/download-extension/"))' "$run/info-$pk") || continue
    fetch "https://extensions.gnome.org$path" "$run/$pk.zip" || continue
    verify_bundle "$run/$pk.zip" "$uuid" "$major" || continue
    gnome-extensions install --force "$run/$pk.zip" || continue
    schema="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$uuid/schemas"
    if [[ $pk == 779 ]]; then
      for setting in 'history-size 50' 'cache-only-favorites true' 'cache-images false' 'clear-on-boot true'; do
        gsettings --schemadir "$schema" set org.gnome.shell.extensions.clipboard-indicator ${setting% *} "${setting##* }" || continue 2
      done
    elif [[ $pk == 1460 ]]; then
      gsettings --schemadir "$schema" set org.gnome.shell.extensions.vitals update-time 5 || continue
      gsettings --schemadir "$schema" set org.gnome.shell.extensions.vitals show-gpu false || continue
    fi
    extras+=("$uuid")
  done
  /usr/bin/python3 - "${extras[@]}" <<'PY'
import sys
from gi.repository import Gio
s=Gio.Settings.new('org.gnome.shell')
s['disabled-extensions']=[x for x in s['disabled-extensions'] if x not in sys.argv[1:]]
s['enabled-extensions']=list(dict.fromkeys(s['enabled-extensions']+sys.argv[1:]))
Gio.Settings.sync()
print('Additional extensions enabled:',*sys.argv[1:])
PY
  if (( ${#extras[@]} != 4 )); then echo 'Some extensions were unavailable or incompatible. Retry with extras.'; exit 1; fi
)
desktop_setup() (
  local work major uuid path
  work=$(mktemp -d) || exit 1
  trap 'rm -rf -- "$work"' EXIT
  major=$(gnome-shell --version | awk '{print int($NF)}')
  local -a downloads=("$jp_id")
  if [[ $dock_id != dock@a5os ]]; then downloads+=("$dock_id"); fi
  for uuid in "${downloads[@]}"; do
    fetch "https://extensions.gnome.org/extension-info/?uuid=$uuid&shell_version=$major" "$work/info" || exit 1
    path=$(jq -er --arg id "$uuid" 'select(.uuid==$id) | .download_url | select(startswith("/download-extension/"))' "$work/info") || exit 1
    fetch "https://extensions.gnome.org$path" "$work/$uuid.zip" || exit 1
    verify_bundle "$work/$uuid.zip" "$uuid" "$major" || exit 1
  done
  for uuid in "${downloads[@]}"; do
    gnome-extensions install --force "$work/$uuid.zip" || exit 1
  done
  install_style "$major" || exit 1
  configure_desktop || exit 1
  echo 'Log out and back in or restart to activate the desktop changes.'
)
account_files() {
  local appsdir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
  mkdir -p "$appsdir" "$bin" "$lib"
  cat > "$lib/tailscale-ui" <<'UI'
#!/usr/bin/env bash
if pgrep -u "$UID" -f '^(/usr/bin/)?tailscale systray( |$)' >/dev/null; then
  if command -v zenity >/dev/null; then
    zenity --info --title=Tailscale --text="Tailscale is in the top bar. Click its tray icon to manage your connection."
  fi
  exit 0
fi
exec /usr/bin/tailscale systray
UI
  chmod 755 "$lib/tailscale-ui"
  cat > "$bin/tailscale-connect" <<'CONNECT'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --interactive ]]; then
  trap 'read -r -p "Press Enter to close." || true' EXIT
fi
state() {
  timeout -k 2 6 tailscale status --json | jq -er '.BackendState'
}
if ! systemctl is-active --quiet tailscaled; then
  sudo systemctl enable --now tailscaled
fi
before=$(state) || { echo 'Cannot read Tailscale status.'; exit 1; }
case "$before" in
  Running) ;;
  NeedsLogin|Stopped|NoState) sudo tailscale up ;;
  NeedsMachineAuth) echo 'Approve this device in your Tailscale admin console.'; exit 1 ;;
  Starting) sleep 3 ;;
  *) echo "Tailscale status: $before"; exit 1 ;;
esac
after=$(state)
if [[ $after != Running ]]; then echo "Tailscale status: $after"; exit 1; fi
echo 'Tailscale is running.'
tailscale ip -4 || true
if ! pgrep -u "$UID" -f '^(/usr/bin/)?tailscale systray( |$)' >/dev/null; then
  nohup "$HOME/.local/lib/p2/tailscale-ui" </dev/null >/dev/null 2>&1 &
fi
echo 'Use the Tailscale icon in the top bar to manage the connection.'
CONNECT
  chmod 755 "$bin/tailscale-connect"
  if [[ ${1:-} == connect ]]; then return 0; fi
  cat > "$bin/workstation-signins" <<'SIGNINS'
#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.local/bin:$HOME/.local/share/mise/shims:$HOME/.local/agy/bin:$HOME/.agy/bin:$PATH"
[[ -t 0 ]] || { echo 'Open Workstation Sign-ins in Applications.'; exit 1; }
appsdir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ask() {
  local answer
  read -r -p "$1 [Enter = yes, s = skip, q = quit] " answer || exit 0
  case $answer in q|Q) exit 0;; ''|y|Y) return 0;; *) return 1;; esac
}
pause_step() {
  read -r -p 'Return here after finishing. Press Enter to continue. ' unused || exit 0
}
open_app() {
  local title=$1 id=$2 file dir
  for dir in "$appsdir" /usr/share/applications /var/lib/snapd/desktop/applications; do
    file="$dir/$id.desktop"
    if [[ -f $file ]]; then
      if ask "Open $title for sign-in?"; then
        if gio launch "$file"; then pause_step; else echo "Could not open $title"; fi
      fi
      return
    fi
  done
  echo "$title launcher unavailable"
}
cli() {
  local tool=$1
  command -v "$tool" >/dev/null || { echo "$tool unavailable"; return; }
  shift
  if timeout -k 2 10 "$tool" "$@" >/dev/null 2>&1; then echo "$tool already signed in"; return; fi
  if ask "Sign into $tool?"; then
    case $tool in
      claude) claude auth login ;;
      *) "$tool" login ;;
    esac
    if timeout -k 2 10 "$tool" "$@" >/dev/null 2>&1; then echo "$tool connected"; else echo "$tool sign-in unconfirmed"; fi
  fi
}
echo 'Workstation Sign-ins'
echo 'Use the official app or browser for each account. This guide does not log prompts or answers.'
if command -v tailscale >/dev/null; then
  if ! pgrep -u "$UID" -f '^(/usr/bin/)?tailscale systray( |$)' >/dev/null; then
    nohup "$HOME/.local/lib/p2/tailscale-ui" </dev/null >/dev/null 2>&1 &
  fi
  state=$(timeout -k 2 6 tailscale status --json 2>/dev/null | jq -r '.BackendState' 2>/dev/null || true)
  if [[ $state == Running ]]; then echo 'Tailscale connected'
  elif ask 'Connect Tailscale and sign in if prompted?'; then
    sudo tailscale up || echo 'Tailscale connection unconfirmed'
  fi
fi
cli codex login status
cli claude auth status
cli agy login --status
open_app 'ChatGPT / Codex' chatgpt
open_app 'Claude Desktop' com.anthropic.Claude
open_app 'T3 Code Nightly' t3code
open_app Discord discord_discord
open_app Spotify spotify_spotify
open_app X p2-x
echo 'Guide complete. Reopen Workstation Sign-ins to finish deferred accounts.'
pause_step
SIGNINS
  chmod 755 "$bin/workstation-signins"
  cat > "$appsdir/p2-signins.desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=Workstation Sign-ins
Comment=Connect workstation accounts
Exec="$bin/workstation-signins"
Terminal=true
Icon=system-users
Categories=Settings;
ENTRY
  if command -v update-desktop-database >/dev/null; then update-desktop-database "$appsdir" || true; fi
}
setup_tailscale() (
  local work base
  work=$(mktemp -d) || exit 1
  trap 'rm -rf -- "$work"' EXIT
  . /etc/os-release
  base="https://pkgs.tailscale.com/stable/ubuntu/$VERSION_CODENAME"
  fetch "$base.noarmor.gpg" "$work/key" &&
  fetch "$base.tailscale-keyring.list" "$work/list" &&
  sudo install -Dm644 "$work/key" /usr/share/keyrings/tailscale-archive-keyring.gpg &&
  sudo install -Dm644 "$work/list" /etc/apt/sources.list.d/tailscale.list &&
  sudo apt-get -o APT::Update::Error-Mode=any update &&
  sudo apt-get --no-remove -y install tailscale &&
  sudo systemctl enable --now tailscaled &&
  tailscale version || exit 1
  account_files connect || exit 1
  tailscale configure systray --enable-startup=freedesktop || exit 1
  if ! timeout -k 2 6 tailscale status >/dev/null 2>&1; then
    echo 'Run tailscale-connect to connect.'
  fi
)
check() {
  local failed=0
  dock verify || failed=1
  timeout -k 2 6 snap list chromium || failed=1
  if [[ -f /var/snap/chromium/current/policies/managed/p2-x.json ]]; then
    echo 'X policy present. Confirm registration in Chromium at chrome://apps.'
  else
    echo 'X launcher only or external Chromium policy.'
  fi
  gsettings get org.gnome.shell favorite-apps | grep -F p2-x.desktop || failed=1
  [[ $(xdg-settings get default-web-browser) == chromium_chromium.desktop ]] || failed=1
  gnome-extensions list --active | grep -Fx "$style_id" || failed=1
  tailscale version || failed=1
  systemctl is-active tailscaled || failed=1
  for uuid in "$dock_id" "$jp_id"; do
    gnome-extensions list --active | grep -Fx "$uuid" || failed=1
  done
  uname -r
  lspci -k | grep -EA3 "VGA|3D controller|Display controller" || true
  if has_nvidia; then nvidia-smi --query-gpu=name,driver_version,temperature.gpu,power.draw --format=csv || failed=1; fi
  powerprofilesctl get || failed=1
  cat /sys/devices/system/cpu/cpufreq/policy0/energy_performance_preference 2>/dev/null || true
  sensors || failed=1
  for tool in gcc g++ git cmake ninja clang python3 pipx node npm claude agy; do
    "$tool" --version | sed -n '1p' || failed=1
  done
  if [[ $arch == amd64 ]]; then timeout -k 2 6 snap list discord spotify || failed=1; fi
  podman info --format '{{.Host.Security.Rootless}}' | grep -Fx true || failed=1
  dpkg-query -W claude-desktop chatgpt || failed=1
  if read -r pkg < "$HOME/.local/state/p2-setup/t3-package"; then
    dpkg-query -W -f='${db:Status-Status} ${Package} ${Version}\n' "$pkg" | grep -i '^installed .*nightly' || { echo 'T3 Code Nightly missing'; failed=1; }
  else
    echo 'T3 Code installation unverified'
    failed=1
  fi
  return "$failed"
}
drivers_pkgs=(ubuntu-drivers-common linux-firmware fwupd pciutils)
case $(awk '/vendor_id/ {print $3; exit}' /proc/cpuinfo) in
  GenuineIntel) drivers_pkgs+=(intel-microcode) ;;
  AuthenticAMD) drivers_pkgs+=(amd64-microcode) ;;
esac
devtools_pkgs=(build-essential git git-lfs cmake ninja-build pkg-config gdb clang clangd python3-venv python3-pip pipx nodejs npm ripgrep jq shellcheck tmux fzf zoxide bat eza fd-find tree gh lazygit git-delta sqlite3 postgresql-client redis-tools httpie yq hyperfine btop iotop nvtop ffmpeg imagemagick poppler-utils tesseract-ocr rsync unzip 7zip parallel uv golang-go rustc cargo curl)
agents_pkgs=(tmux xvfb xauth openbox dbus-daemon python3-venv fonts-liberation libnss3 libatk-bridge2.0-0t64 libasound2t64 libgbm1 libxkbcommon0 libxcomposite1 libxdamage1 libxrandr2 libxfixes3 libx11-xcb1 libgtk-3-0t64 libdrm2 libatspi2.0-0t64)
containers_pkgs=(podman buildah podman-compose uidmap fuse-overlayfs slirp4netns)
performance_pkgs=(power-profiles-daemon lm-sensors nvme-cli)
other_pkgs=(wl-clipboard "${drivers_pkgs[@]}" "${agents_pkgs[@]}" "${containers_pkgs[@]}" "${performance_pkgs[@]}" "${desktop_packages[@]}")
state=$HOME/.local/state/p2-setup
bin=$HOME/.local/bin
lib=$HOME/.local/lib/p2
export PATH="$bin:$HOME/.local/share/mise/shims:$PATH"
apt_install() {
  local options=()
  if [[ ${1:-} == --no-install-recommends ]]; then
    options+=(--no-install-recommends)
    shift
  fi
  if [[ ! -e ${P2_APT_STAMP:-$run/updated} ]]; then
    sudo apt-get -o APT::Update::Error-Mode=any update
    touch "${P2_APT_STAMP:-$run/updated}"
  fi
  local pkg resolved=()
  local candidates
  candidates=$(LC_ALL=C apt-cache policy "$@" 2>/dev/null | LC_ALL=C awk '/^[^ ]+:$/ {p=$1; sub(/:$/,"",p)} /Candidate:/ && $2!="(none)" {print p}')
  for pkg in "$@"; do
    if grep -Fxq "$pkg" <<<"$candidates"; then resolved+=("$pkg")
    elif [[ $pkg == uv || $pkg == lazygit ]]; then echo "Using alternate installer for $pkg"
    else echo "Unavailable on $VERSION_CODENAME, skipping $pkg"; echo "$pkg" >> "$run/skipped"; fi
  done
  (( ${#resolved[@]} )) || return 1
  sudo apt-get --no-remove "${options[@]}" -y install "${resolved[@]}"
}
drivers() {
  apt_install "${drivers_pkgs[@]}"
  ubuntu-drivers devices
  if ubuntu-drivers install --help | grep -F -- --recommended >/dev/null; then
    sudo ubuntu-drivers install --recommended
  else
    sudo ubuntu-drivers install
  fi
  if has_nvidia && [[ -L /boot/vmlinuz ]]; then
    local kernel
    kernel=$(basename "$(readlink -f /boot/vmlinuz)")
    modinfo -k "${kernel#vmlinuz-}" -F version nvidia || echo "Check NVIDIA after reboot with doctor."
  fi
  fwupdmgr refresh && fwupdmgr get-updates || echo 'Review firmware output. No automatic firmware flashing.'
}
devtools() {
  # Clang recommends the LLVM development kit, which the compiler does not need.
  apt_install --no-install-recommends "${devtools_pkgs[@]}"
  git lfs install --skip-repo
  mkdir -p "$bin"
  if ! command -v fd >/dev/null; then ln -s /usr/bin/fdfind "$bin/fd"; fi
  if ! command -v bat >/dev/null; then ln -s /usr/bin/batcat "$bin/bat"; fi
  if ! command -v uv >/dev/null; then
    pipx install uv
  fi
  if ! command -v lazygit >/dev/null; then echo 'Will use mise for lazygit'; fi
  if ! command -v mise >/dev/null; then
    fetch https://mise.run "$run/mise.sh"
    MISE_INSTALL_PATH="$bin/mise" sh "$run/mise.sh"
  fi
  local spec
  local specs=(node@lts pnpm@latest bun@latest yarn@latest)
  if ! command -v lazygit >/dev/null; then specs+=(lazygit@latest); fi
  for spec in "${specs[@]}"; do
    if ! mise current "${spec%@*}" 2>/dev/null | grep -q '[[:alnum:]]'; then
      mise use --global "$spec"
    fi
  done
  mise reshim
  if ! grep -Fq '.local/share/mise/shims' "$HOME/.profile" 2>/dev/null; then
    printf '\n%s\n' 'export PATH="$HOME/.local/bin:$HOME/.local/share/mise/shims:$PATH"' >> "$HOME/.profile"
  fi
  if ! grep -Eq 'zoxide init bash' "$HOME/.bashrc" 2>/dev/null; then
    printf '\n%s\n' 'command -v zoxide >/dev/null && eval "$(zoxide init bash)"' >> "$HOME/.bashrc"
  fi
}
containers() {
  apt_install "${containers_pkgs[@]}"
  podman info --format '{{.Host.Security.Rootless}}' | grep -Fx true
}
performance() {
  apt_install "${performance_pkgs[@]}"
  powerprofilesctl set balanced || sudo powerprofilesctl set balanced
  powerprofilesctl get
  sudo systemctl enable --now fstrim.timer
  local w i
  w=$(sysctl -n fs.inotify.max_user_watches)
  i=$(sysctl -n fs.inotify.max_user_instances)
  printf 'fs.inotify.max_user_watches = %d\nfs.inotify.max_user_instances = %d\n' \
    "$((w>1048576?w:1048576))" "$((i>1024?i:1024))" > "$run/watch.conf"
  sudo install -m644 "$run/watch.conf" /etc/sysctl.d/90-p2-workspaces.conf
  sudo sysctl -p /etc/sysctl.d/90-p2-workspaces.conf
}
workspace_files() {
  local units=$HOME/.config/systemd/user appsdir=$HOME/.local/share/applications tool
  mkdir -p "$HOME/Projects/worktrees" "$HOME/Agents"/{instructions,logs,screenshots,temporary,workspaces} "$lib" "$bin" "$units" "$appsdir"
  for tool in start desktop list attach stop status worktree doctor clean update run job browser; do
    if [[ -e $bin/agent-$tool || -L $bin/agent-$tool ]]; then
      [[ $(readlink "$bin/agent-$tool") == "$lib/agent" ]] || { echo "Existing agent-$tool left unchanged"; return 1; }
    fi
  done
  cat > "$lib/agent" <<'HELPER'
#!/usr/bin/env bash
# P2 managed workspace helper
set -euo pipefail
umask 077
export PATH="$HOME/.local/bin:$HOME/.local/share/mise/shims:$HOME/.local/agy/bin:$HOME/.agy/bin:$PATH"
base=$HOME/Agents
self=$HOME/.local/lib/p2/agent
pw=$HOME/.local/share/p2/playwright/bin
action=${0##*/}
action=${action#agent-}
if [[ $action == agent ]]; then action=${1:-help}; shift || true; fi
name=${1:-main}
validate() {
  [[ $name =~ ^[a-zA-Z0-9][a-zA-Z0-9_-]{0,39}$ ]] || { echo "Use a short alphanumeric workspace name with optional - or _"; exit 2; }
}
unit=p2-job-$name.service
mux=(tmux -L "p2-$name")
case $action in
  start|desktop)
    validate
    if ! command -v tmux >/dev/null; then echo 'Install the agents section first.'; exit 1; fi
    if [[ ${2:-} == --detach ]] && systemctl --user is-active --quiet "$unit"; then
      echo "Workspace $name already exists. Choose a different name." >&2
      exit 1
    fi
    if ! systemctl --user is-active --quiet "$unit"; then
      mkdir -p "$base/workspaces/$name"
      cwd=$PWD
      if [[ $cwd == "$HOME" || $cwd == / ]]; then cwd=$base/workspaces/$name; fi
      systemd-run --user --collect --unit="$unit" --slice=p2agents.slice \
        --property=LimitNOFILE=65536:$(ulimit -Hn) --property=Nice=5 --service-type=exec \
        --working-directory="$cwd" "$self" server "$name" "$action"
    elif [[ $action == desktop ]] && ! "${mux[@]}" show-environment DISPLAY >/dev/null 2>&1; then
      echo "Use a different name for a desktop. $name is already a terminal."; exit 1
    fi
    for i in {1..100}; do
      if "${mux[@]}" has-session -t work 2>/dev/null; then
        if [[ ${2:-} == --detach ]]; then echo "Started $name"; exit 0; fi
        exec "$self" attach "$name"
      fi
      sleep .1
    done
    echo "Workspace unavailable. Check journalctl --user -u $unit"; exit 1 ;;
  server)
    validate
    unset DISPLAY WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS SESSION_MANAGER SSH_AUTH_SOCK
    export AGENT_WORKSPACE=$name AGENT_PROFILE="$base/workspaces/$name/browser" AGENT_GUIDE="$base/instructions/WORKSPACE.md"
    if [[ $2 == desktop ]]; then
      exec xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' dbus-run-session -- "$self" serve "$name" desktop
    fi
    exec "$self" serve "$name" terminal ;;
  serve)
    validate
    if [[ $2 == desktop ]]; then openbox --sm-disable & fi
    "${mux[@]}" -f /dev/null new-session -d -s work -c "$PWD" /bin/bash -i
    while "${mux[@]}" has-session -t work 2>/dev/null; do sleep 3; done ;;
  attach) validate; unset TMUX; exec "${mux[@]}" attach-session -E -t work ;;
  list|status)
    systemctl --user list-units 'p2-job-*.service' --no-pager
    if [[ $action == status ]]; then
      systemctl --user show p2agents.slice -p MemoryCurrent -p MemoryHigh -p CPUUsageNSec -p TasksCurrent
      df -h "$HOME"
    fi ;;
  stop) validate; systemctl --user stop "$unit" ;;
  worktree)
    validate
    root=$(git rev-parse --show-toplevel)
    dest="$HOME/Projects/worktrees/${root##*/}-$name"
    git worktree add -b "agent/$name" "$dest" HEAD
    echo "Work in $dest" ;;
  job)
    if [[ $# == 0 ]]; then echo 'Usage: agent-job COMMAND [ARGS...]'; exit 2; fi
    if grep -Fq '/p2agents.slice/' /proc/self/cgroup; then exec "$@"; fi
    exec systemd-run --user --scope --expand-environment=no --quiet --slice=p2agents.slice -- nice -n 5 "$@" ;;
  run)
    if [[ $# == 0 ]]; then echo 'Usage: agent-run COMMAND [ARGS...]'; exit 2; fi
    exec systemd-inhibit --what=sleep --mode=block --why="Active agent job" -- "$@" ;;
  browser)
    if [[ -z ${AGENT_WORKSPACE:-} ]]; then
      # One-shot screenshots from a non-interactive T3 agent get a private profile.
      export AGENT_WORKSPACE="once-$$-$RANDOM" AGENT_PROFILE=temporary AGENT_ONESHOT=1
      unset WAYLAND_DISPLAY
      exec xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' "$pw/python" "$HOME/.local/lib/p2/browser.py" "$@"
    fi
    : "${AGENT_PROFILE:?Start with agent-desktop NAME}"
    : "${DISPLAY:?Use agent-desktop NAME}"
    exec "$pw/python" "$HOME/.local/lib/p2/browser.py" "$@" ;;
  doctor)
    failed=0
    for t in git rg fd tmux fzf gh bun pnpm yarn mise uv python3 go cargo node npm podman buildah podman-compose hyperfine Xvfb openbox codex claude agy; do
      command -v "$t" || { echo "Missing $t"; failed=1; }
    done
    "$pw/playwright" --version || failed=1
    "$pw/python" "$HOME/.local/lib/p2/browser.py" --test || failed=1
    if ! xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' dbus-run-session -- "$pw/python" "$HOME/.local/lib/p2/browser.py" --display-test; then failed=1; fi
    systemctl --user cat p2agents.slice >/dev/null || failed=1
    for key in max_user_instances max_user_watches; do echo "$key $(cat /proc/sys/fs/inotify/$key)"; done
    "$self" clean
    exit "$failed" ;;
  clean)
    echo 'Preview only. No files will be deleted.'
    df -h "$HOME"
    usage=$(df -P "$HOME" | awk 'END {print $5+0}')
    if ((usage>=85)); then echo 'WARNING less than 15% disk space free'; fi
    for dir in "$HOME/.cache" "$HOME/.npm" "$base/temporary" "$HOME/Projects/worktrees"; do
      if [[ -d $dir ]]; then du -sh "$dir"; fi
    done
    find "$base/temporary" -type f -mtime +14 -print
    for dir in "$HOME/Projects/worktrees/"*; do
      if [[ -f $dir/.git ]]; then git -C "$dir" status --short --branch; fi
    done
    if git rev-parse --git-dir >/dev/null 2>&1; then git worktree prune --dry-run --verbose; fi ;;
  update)
    if systemctl --user list-units --plain --no-legend 'p2-job-*.service' | grep -q p2-job; then
      echo 'Stop active agent workspaces before updating.'; exit 1
    fi
    case ${1:-} in
      playwright) "$pw/pip" install --upgrade playwright; if [[ ! -x /snap/bin/chromium ]]; then "$pw/playwright" install chromium; fi ;;
      claude) claude update ;;
      codex)
        if [[ $(readlink -f "$(command -v codex)") == "$HOME/.local/lib/node_modules/@openai/codex/"* ]]; then
          npm install --global --prefix "$HOME/.local" @openai/codex@latest
        else
          echo 'Use the updater from your existing Codex installation.'
        fi ;;
      runtimes) mise upgrade ;;
      *) echo 'Choose agent-update playwright, codex, claude or runtimes. Update desktop apps through their own updaters.' ;;
    esac ;;
  *) echo 'agent-start|desktop|attach|stop|worktree NAME, agent-list, agent-job COMMAND, agent-run COMMAND, agent-browser URL, agent-status, agent-doctor, agent-update, agent-clean' ;;
esac
HELPER
  chmod 755 "$lib/agent"
  for tool in start desktop list attach stop status worktree doctor clean update run job browser; do
    ln -sfn "$lib/agent" "$bin/agent-$tool"
  done
  cat > "$lib/browser.py" <<'PY'
import os, sys, tempfile, time
from pathlib import Path
from playwright.sync_api import sync_playwright
test = sys.argv[1:] in (['--test'], ['--display-test'])
headless = sys.argv[1:] == ['--test']
snap = Path('/snap/bin/chromium')
profiles = Path.home()/'snap/chromium/common/p2-agents'
if snap.exists():
    profiles.mkdir(mode=0o700,parents=True,exist_ok=True)
with sync_playwright() as pw, tempfile.TemporaryDirectory(dir=profiles if snap.exists() else None) as tmp:
    transient = test or os.environ.get('AGENT_ONESHOT') == '1'
    profile = tmp if transient else os.environ['AGENT_PROFILE']
    if snap.exists() and not transient:
        name = os.environ['AGENT_WORKSPACE']
        if not name or Path(name).name != name or name in ('.','..'):
            raise ValueError('Invalid agent workspace')
        profile = str(profiles/name)
    env = os.environ.copy()
    env.pop('WAYLAND_DISPLAY',None)
    env['XDG_SESSION_TYPE']='x11'
    # Snap needs the user systemd bus for process tracking. Keep the virtual X display.
    bus = Path(env.get('XDG_RUNTIME_DIR',f'/run/user/{os.getuid()}'))/'bus'
    if snap.exists() and bus.is_socket():
        env['DBUS_SESSION_BUS_ADDRESS'] = f'unix:path={bus}'
    ctx = pw.chromium.launch_persistent_context(profile, headless=headless, env=env,
        args=[] if headless else ["--ozone-platform=x11"],
        executable_path=str(snap) if snap.exists() else None,
        chromium_sandbox=True, viewport=dict(width=1600, height=900))
    try:
        page = ctx.pages[0]
        if test:
            page.set_content('<title>P2 test</title><h1>P2 workspace test</h1>')
            assert page.title() == 'P2 test'
            assert page.screenshot().startswith(b'\x89PNG')
            print('Playwright Chromium passed', 'headless' if headless else 'virtual display')
        else:
            url = sys.argv[1] if len(sys.argv)>1 else 'about:blank'
            page.goto(url, wait_until='load')
            out = Path.home()/'Agents'/'screenshots'/f"{os.environ['AGENT_WORKSPACE']}-{time.time_ns()}.png"
            page.screenshot(path=str(out))
            print(out)
    finally:
        ctx.close()
PY
  local limit
  limit=$(awk '/^MemTotal:/ {x=int($2*0.60/1048576); if(x<1)x=1; if(x>18)x=18; print x}' /proc/meminfo)
  cat > "$units/p2agents.slice" <<UNIT
[Unit]
Description=P2 background agent workspaces
[Slice]
CPUWeight=25
IOWeight=25
MemoryHigh=${limit}G
MemoryAccounting=yes
CPUAccounting=yes
IOAccounting=yes
UNIT
  cat > "$appsdir/p2-agent-workspace.desktop" <<LAUNCH
[Desktop Entry]
Type=Application
Name=Agent Workspace
Comment=Open or resume the main background workspace
Terminal=true
Exec="$bin/agent-start" main
Icon=utilities-terminal
Categories=Development;
LAUNCH
  workstation_instructions
}
workstation_instructions() {
  local tool
  mkdir -p "$lib" "$HOME/Agents/instructions"
  cat > "$lib/instructions.py" <<'INSTRUCTIONS'
#!/usr/bin/python3
"""Install or refresh only the managed section in each provider's instructions."""
from pathlib import Path
import os, sys, tempfile, hashlib, shutil, datetime, json

home = Path.home()
source = home/'Agents/instructions/WORKSPACE.md'
start, end = '<!-- p2-workstation:begin -->', '<!-- p2-workstation:end -->'
stamp = datetime.datetime.now().strftime('%Y%m%d-%H%M%S-%f')
saved = home/'.local/state/p2-setup/instructions-backup'/stamp
def install(path, guide, canonical=False):
    path = path.expanduser()
    if path.is_symlink():
        destination = path.resolve()
        if destination == source.resolve() and not canonical:
            return
        if not destination.is_relative_to(home) or not destination.is_file():
            raise SystemExit(f'Leaving unresolved or external symlink unchanged: {path}')
        path = destination
    path.parent.mkdir(parents=True,exist_ok=True)
    old = path.read_bytes() if path.exists() else b''
    text = old.decode()
    if canonical and hashlib.sha256(old).hexdigest() == '46dd04d105df46248e61fa0873d6be80b24833645d5f09f5a9b6afad83305f10':
        text = ''
    section = start+'\n'+guide.strip()+'\n'+end
    if start in text or end in text:
        if text.count(start)!=1 or text.count(end)!=1 or text.index(start)>text.index(end):
            raise SystemExit(f'Invalid managed section in {path}. No replacement made.')
        new = text[:text.index(start)]+section+text[text.index(end)+len(end):]
    else:
        new = text+('\n\n' if text else '')+section+'\n'
    if new.encode()==old:return
    if old:
        saved.mkdir(parents=True,exist_ok=True,mode=0o700)
        shutil.copy2(path,saved/(hashlib.sha256(str(path).encode()).hexdigest()[:10]+'-'+path.name))
    with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as f:
        f.write(new.encode())
    if path.exists():shutil.copymode(path,f.name)
    os.replace(f.name,path)
    print('Updated',path)
def targets():
    # T3 can give providers dedicated configuration directories.
    t3 = Path(os.environ.get('T3CODE_HOME') or home/'.t3')
    settings = t3/'userdata/settings.json'
    if settings.is_file():
        try:
            providers = json.loads(settings.read_text()).get('providerInstances',{})
        except (OSError,ValueError):
            print('Could not read T3 settings. Installing standard instructions only.',file=sys.stderr)
            providers = {}
        for provider in providers.values():
            if not isinstance(provider,dict) or provider.get('enabled') is False:continue
            filename = {'codex':'AGENTS.md','claudeAgent':'CLAUDE.md'}.get(provider.get('driver'))
            cfg = provider.get('config')
            folder = cfg.get('homePath') if isinstance(cfg,dict) else None
            if filename and isinstance(folder,str) and folder:
                directory = Path(folder).expanduser().resolve()
                if directory.is_relative_to(home/'.local/lib') or directory.is_relative_to(home/'.t3'):
                    yield directory/filename
    for var,folder,filename in [('CODEX_HOME','.codex','AGENTS.md'),('CLAUDE_CONFIG_DIR','.claude','CLAUDE.md'),('GEMINI_HOME','.gemini','GEMINI.md')]:
        for parent in {home/folder,Path(os.environ.get(var) or home/folder).expanduser()}:
            if parent.resolve().is_relative_to(home):yield parent/filename
    for p in sys.argv[1:]:
        if not p.startswith('--'):
            dest=Path(p)
            if not dest.resolve().is_relative_to(home):raise SystemExit('Instruction target outside home')
            yield dest
if '--init' in sys.argv:
    install(source,sys.stdin.read(),True)
text=source.read_text()
guide=text.split(start,1)[1].split(end,1)[0].strip()
for path in dict.fromkeys(targets()):
    install(path,guide)
    if path.name=='AGENTS.md' and path.with_name('AGENTS.override.md').is_file() and path.with_name('AGENTS.override.md').read_text().strip():
        install(path.with_name('AGENTS.override.md'),guide)
INSTRUCTIONS
  /usr/bin/python3 "$lib/instructions.py" --init <<'GUIDE'
# Ubuntu workstation workflow

Use these defaults for authorized development work. Follow the user's requests and the project's instructions. Adapt to the tools actually available. These conventions grant no extra permissions.

- Inspect the repository, current branch and uncommitted changes first. Use the project's lockfile, tool versions, test commands and conventions. Use installed tools directly, diagnose failures and retry appropriate fixes before asking the user for routine steps.
- For concurrent tasks in the same repository, use an existing dedicated worktree or run `agent-worktree NAME` from the repository. Work in the path it prints. Choose a unique short name. A new worktree starts at HEAD and excludes uncommitted edits. Never discard changes, switch someone else's branch or remove someone else's worktree.
- For CPU or I/O intensive builds and test suites, use `agent-job COMMAND [ARGS...]`. It runs in the current directory with lower priority and shared resource limits. For a long command that needs to prevent sleep, use `agent-job agent-run COMMAND [ARGS...]`. Keep ordinary interactive work responsive.
- For a persistent terminal, run `agent-start NAME --detach` or `agent-desktop NAME --detach` for a dedicated virtual display. Use only your own named session. Run commands with `tmux -L p2-NAME send-keys -t work 'COMMAND' Enter` and inspect results with `tmux -L p2-NAME capture-pane -pt work`. Check with `agent-list` or `agent-status`. A human can reconnect with `agent-attach NAME`. Stop your own finished session with `agent-stop NAME`. Sessions survive terminal closure, not reboot.
- For frontend changes, run the app on localhost, exercise the affected interactions and inspect screenshots before declaring success. Use `agent-browser URL` for screenshots on an isolated virtual display. It prints a PNG path under ~/Agents/screenshots. Use ~/.local/share/p2/playwright/bin/python for interaction tests. When using Ubuntu's Chromium Snap, use /snap/bin/chromium, sandboxing enabled and a fresh profile under ~/snap/chromium/common/p2-agents. Never reuse the human's browser profile, desktop, clipboard or personal sign-ins for development tests.
- Run relevant tests, lint and builds. Inspect the final diff. Report what passed and what remains unverified. Keep services on loopback by default. Prefer rootless Podman for isolated builds. Do not expose secrets or change permissions to get around a failed check.
- Clean up the temporary processes, files and containers you created once they are no longer needed. Preserve useful artifacts and outstanding changes. Use `agent-clean` for a read-only disk report and `agent-doctor` for workstation diagnostics. Helpers normally live in ~/.local/bin. If a helper is unavailable, use an appropriate project-local equivalent and note any limitations.
GUIDE
  for tool in AGENTS.md CLAUDE.md; do
    if [[ ! -e $HOME/Agents/$tool && ! -L $HOME/Agents/$tool ]]; then
      ln -s instructions/WORKSPACE.md "$HOME/Agents/$tool"
    fi
  done
}
agents() {
  apt_install "${agents_pkgs[@]}" nodejs npm snapd
  if [[ ! -x /snap/bin/chromium ]]; then sudo snap install chromium; fi
  if ! command -v codex >/dev/null; then
    npm install --global --prefix "$HOME/.local" @openai/codex
  fi
  workspace_files
  systemctl --user daemon-reload
  local v=$HOME/.local/share/p2/playwright
  if [[ ! -x $v/bin/python ]]; then python3 -m venv "$v"; fi
  "$v/bin/pip" install playwright
  if [[ ! -x /snap/bin/chromium ]]; then "$v/bin/playwright" install chromium; fi
  "$v/bin/python" "$lib/browser.py" --test
}
doctor() {
  local rc=0
  check || rc=1
  "$bin/agent-doctor" || rc=1
  return "$rc"
}
# Each step runs in its own shell so a failure cannot skip the rest of the plan.
perform_step() {
  local step=$1 tmp=$run
  case "$step" in
    drivers|devtools|containers|performance|agents|files|dock|workstation_instructions|doctor) "$step" ;;
    desktop) apt_install python3-gi curl jq gnome-shell-extension-manager; desktop_setup ;;
    flatpak)
      apt_install flatpak
      sudo flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
      flatpak remotes --system --columns=name | grep -Fx flathub ;;
    browser) apt_install snapd xdg-utils; setup_browser ;;
    x|x-shortcut)
      apt_install snapd curl file python3-gi
      snap list chromium >/dev/null 2>&1 || sudo snap install chromium
      if [[ $step == x-shortcut ]]; then export P2_X_POLICY=0; else export P2_X_POLICY=1; fi
      x_app ;;
    extras) apt_install curl jq python3-gi gnome-shell-extension-manager; extra_extensions ;;
    tailscale)
      apt_install curl jq wl-clipboard
      if ! compgen -G '/usr/share/gnome-shell/extensions/*appindicator*' >/dev/null; then
        apt_install gnome-shell-extension-appindicator
      fi
      setup_tailscale ;;
    discord|spotify) apt_install snapd; install_app "$step" ;;
    t3-nightly|claude-desktop|chatgpt|claude|agy)
      apt_install curl jq
      install_app "$step" ;;
    accounts) account_files ;;
    preview)
      echo "Ubuntu $VERSION_ID $arch. APT simulation only. External downloads and hardware-specific drivers excluded."
      if command -v ubuntu-drivers >/dev/null; then ubuntu-drivers devices; fi
      echo "Developer tools (required dependencies only)"
      LC_ALL=C apt-get -s --no-remove --no-install-recommends install "${devtools_pkgs[@]}"
      echo "Other default packages (independent simulation)"
      LC_ALL=C apt-get -s --no-remove install "${other_pkgs[@]}" ;;
    *) echo "Unknown installer step $step" >&2; return 2 ;;
  esac
  if [[ -s $run/skipped ]]; then echo "Missing packages: $(paste -sd ' ' "$run/skipped")"; return 1; fi
}
if [[ ${1:-} == __step ]]; then
  (( EUID != 0 )) || exit 1
  run=${3:?}
  [[ -d $run && -O $run ]] || exit 2
  mkdir -p "$state"
  if [[ ${P2_QUIET:-0} == 1 ]]; then
    sudo() {
      case "$1" in
        apt-get) command sudo -n DEBIAN_FRONTEND=noninteractive "$@" ;;
        *) command sudo -n "$@" ;;
      esac
    }
  fi
  perform_step "${2:?}"
  exit
fi
# Read the embedded interface from fd 3, keeping stdin available for the terminal.
exec /usr/bin/python3 /dev/fd/3 "$script_file" "$VERSION_ID" "$arch" "$@" 3<<'P2_INTERFACE'
import os, sys, curses as c, time, subprocess as sp, tempfile, shutil, re
from pathlib import Path
from datetime import datetime
import textwrap, shlex, locale

locale.setlocale(locale.LC_ALL, "")
script, release, arch, *args = sys.argv[1:]
state = Path.home() / ".local/state/p2-setup"
tty = sys.stdout.isatty() and sys.stdin.isatty()
# A single catalog drives the TUI, the review and the command line.
sections = {
    "System": [
        (
            "drivers",
            "Hardware drivers",
            "Ubuntu recommended drivers, CPU microcode and firmware checks. A restart may be needed.",
        ),
        (
            "performance",
            "Power & storage",
            "Balanced power, SSD TRIM, sensor tools and higher file watch limits.",
        ),
        (
            "tailscale",
            "Tailscale",
            "Install the official package, enable its service and start the tray at login. Includes tailscale-connect.",
        ),
    ],
    "Development": [
        (
            "devtools",
            "Developer tools",
            "Git, compilers, mise, Node, Python, Rust, Go, database clients and terminal tools. Updates shell startup files.",
        ),
        (
            "containers",
            "Rootless containers",
            "Podman, Buildah and Compose with user-level networking.",
        ),
        (
            "agents",
            "Agent workspaces",
            "Codex CLI, global instructions, tmux, resource controls, Playwright and isolated displays. Includes Chromium Snap.",
        ),
        (
            "claude",
            "Claude Code CLI",
            "Install the official Anthropic command line client for this user.",
        ),
        (
            "agy",
            "Antigravity CLI",
            "Install the official Google agy command line client for this user.",
        ),
    ],
    "Desktop": [
        (
            "desktop",
            "GNOME and dock settings",
            "Dark theme, faster animations, translucent panel and a smart-hiding dock on the left. Replaces Ubuntu Dock.",
        ),
        (
            "extras",
            "Extra extensions",
            "Vitals, Caffeine, Clipboard Indicator with 50 items, and Quick Settings Audio Panel.",
        ),
        ("files", "Files bookmarks", "Place Desktop above Documents and preserve other bookmarks."),
        (
            "browser",
            "Chromium as default",
            "Install Chromium and use it for web links. Leave other browsers unchanged.",
        ),
        (
            "flatpak",
            "Flatpak CLI & Flathub",
            "Install the Flatpak command line tool and enable Flathub system-wide.",
        ),
        (
            "dock",
            "Dock favorites",
            "Replace favorites with Chromium, Discord, Spotify, T3 Nightly, X, Files and Terminal, when installed.",
        ),
    ],
    "Applications": [
        (
            "t3-nightly",
            "T3 Code Nightly",
            "Download the newest matching GitHub Nightly release and check its SHA-256 digest.",
        ),
        ("chatgpt", "ChatGPT & Codex", "Install the official ChatGPT desktop app with Codex."),
        (
            "claude-desktop",
            "Claude Desktop",
            "Add the official Anthropic APT repository and install Claude Desktop.",
        ),
        ("discord", "Discord", "Install Discord from the Snap Store."),
        ("spotify", "Spotify", "Install Spotify from the Snap Store."),
        (
            "x",
            "X web app",
            "Install Chromium, pin X and add a machine-wide web app policy. Press X to switch to a user-only shortcut.",
        ),
        (
            "accounts",
            "Sign-in guide",
            "Install the Workstation Sign-ins launcher. Start it with S after setup. Account prompts are never logged.",
        ),
    ],
}
if arch != "amd64":
    sections["Applications"] = [
        r for r in sections["Applications"] if r[0] not in ("discord", "spotify")
    ]
groups = list(sections)
catalog = {k: (title, desc) for rows in sections.values() for k, title, desc in rows}
extras = {
    "doctor": (
        "Workstation check",
        "Check the full workstation profile, including graphics, apps, agents and browsers.",
    ),
    "preview": (
        "APT preview",
        "Simulate the default Ubuntu package groups. Excludes vendor downloads and driver selection.",
    ),
    "workstation_instructions": (
        "Agent instructions",
        "Refresh the shared guide in installed agent profiles.",
    ),
    "x-shortcut": (
        "X shortcut",
        "Install Chromium and pin X for this user without adding a machine-wide policy.",
    ),
}
titles = {**catalog, **extras}
order = [k for k in catalog if k not in ("dock", "accounts")] + ["dock", "accounts"]
defaults = set(order) - {"flatpak"}
if os.getenv("P2_EXTRAS") == "0":
    defaults.discard("extras")
policy = os.getenv("P2_X_POLICY", "1") != "0"
local = {"files", "dock", "accounts", "workstation_instructions", "preview", "doctor"}


def plan(selected):
    return [("x-shortcut" if k == "x" and not policy else k) for k in order if k in selected]


def duration(t):
    m, s = divmod(int(t), 60)
    return f"{m:02}:{s:02}"


def clean(line):
    line = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", line)
    return "".join(ch for ch in line if ch.isprintable()).strip()


def tail(log):
    if not log or not log.exists():
        return []
    with log.open("rb") as f:
        f.seek(max(0, log.stat().st_size - 64000))
        return [s[:450] for l in f.read().decode(errors="replace").splitlines() if (s := clean(l))][
            -300:
        ]


def hint(log):
    lines = tail(log)
    return next(
        (
            l
            for l in reversed(lines)
            if re.search(
                r"error|failed|not found|denied|^E:|unavailable|missing|curl:|sudo:", l, re.I
            )
        ),
        lines[-1] if lines else "No output recorded.",
    )


def auth(prompt=True):
    if not shutil.which("sudo"):
        return False
    if sp.run(["sudo", "-n", "-v"], stdout=sp.DEVNULL, stderr=sp.DEVNULL).returncode == 0:
        return True
    if not tty or not prompt:
        return False
    print(
        "\n  P2  /  Ubuntu administrator access\n  Authenticate to install the selected components.\n",
        flush=True,
    )
    return sp.run(["sudo", "-v"]).returncode == 0


def logdir():
    state.mkdir(parents=True, exist_ok=True)
    folder = state / datetime.now().strftime("run-%Y%m%d-%H%M%S-%f")
    folder.mkdir(mode=0o700)
    return folder


def spawn(k, folder, tmp, verbose=False):
    work = Path(tmp) / k
    work.mkdir()
    log = folder / (k + ".log")
    with open(os.devnull, "wb") if verbose else log.open("xb") as f:
        if not verbose:
            os.chmod(log, 0o600)
        proc = sp.Popen(
            ["bash", script, "__step", k, str(work)],
            stdin=None if verbose else sp.DEVNULL,
            stdout=None if verbose else f,
            stderr=None if verbose else sp.STDOUT,
            env=dict(
                os.environ,
                P2_QUIET="0" if verbose else "1",
                P2_APT_STAMP=str(Path(tmp) / "updated"),
            ),
        )
    return proc, log


def guidance(done):
    msgs = []
    if "accounts" in done:
        msgs.append("Open Workstation Sign-ins when ready.")
    if "drivers" in done:
        msgs.append("Restart Ubuntu to load driver changes.")
    elif "desktop" in done or "extras" in done:
        msgs.append("Sign out and back in to load GNOME changes.")
    if "tailscale" in done:
        msgs.append("Run tailscale-connect to connect Tailscale.")
    return msgs


def login():
    return sp.call([str(Path.home() / ".local/bin/workstation-signins")])


def line_mode(steps, verbose):
    folder = state if verbose else logdir()
    failed = []
    done = []
    with tempfile.TemporaryDirectory(prefix="p2-") as tmp:
        for i, k in enumerate(steps, 1):
            title = titles[k][0]
            if k not in local and not auth():
                print(
                    "Administrator authentication required. Rerun from an Ubuntu terminal.",
                    file=sys.stderr,
                )
                return 1
            start = time.monotonic()
            print(f"  {i:02}/{len(steps):02}  {title:<28}", end="\n" if verbose else "", flush=True)
            proc, log = spawn(k, folder, tmp, verbose)
            rc = proc.wait()
            print(f"  {'FAILED' if rc else 'OK':<7} {duration(time.monotonic() - start)}")
            if rc:
                failed.append(k)
                if not verbose:
                    print("         " + hint(log)[:150])
            else:
                done.append(k)
            if k == "preview" and not verbose:
                for l in log.read_text(errors="replace").splitlines():
                    if "newly installed" in l or l.startswith(("Developer tools (", "Other default packages (")):
                        print("  " + clean(l))
    if not verbose:
        print(f"  Logs  {folder}")
    for msg in guidance(done):
        print("  " + msg)
    if failed:
        print(
            "  Retry  bash "
            + shlex.quote(script)
            + " "
            + " ".join("gnome" if k == "desktop" else k for k in failed)
        )
    return int(bool(failed))


ENTER = (10, 13, c.KEY_ENTER)
BACK = (27, c.KEY_BACKSPACE, 127)


def interface(win):
    global policy
    try:
        c.curs_set(0)
    except c.error:
        pass
    c.set_escdelay(40)
    bold = c.A_BOLD
    accent = ok = alert = bad = bold
    focus = c.A_REVERSE
    if c.has_colors() and c.COLORS >= 8 and "NO_COLOR" not in os.environ:
        bg = c.COLOR_BLACK
        try:
            c.use_default_colors()
            bg = -1
        except c.error:
            pass
        for i, col in enumerate([c.COLOR_CYAN, c.COLOR_GREEN, c.COLOR_YELLOW, c.COLOR_RED], 1):
            c.init_pair(i, col, bg)
        c.init_pair(5, c.COLOR_BLACK, c.COLOR_CYAN)
        accent, ok, alert, bad = [c.color_pair(i) | bold for i in range(1, 5)]
        focus = c.color_pair(5) | bold

    def put(y, s, style=0, x=0):
        try:
            win.addnstr(y, left + x, s, max(0, width - x), style)
        except c.error:
            pass

    def block(y, s, style=0, n=2):
        for j, line in enumerate(textwrap.wrap(s, width)[:n]):
            put(y + j, line, style)

    def frame(title, meta=""):
        nonlocal h, width, left
        win.erase()
        h, w = win.getmaxyx()
        h = min(h, 35)
        width = max(1, min(90, w - 4))
        left = max(0, (w - width) // 2)
        put(1, " P2 ", focus)
        put(1, "WORKSTATION SETUP", bold, 6)
        osname = f"Ubuntu {release}  /  {arch}"
        put(1, osname, accent, width - len(osname))
        put(2, "─" * width, accent)
        put(3, title, bold)
        put(3, meta, accent, width - len(meta))
        put(h - 4, "─" * width, accent)

    def key():
        win.refresh()
        ch = win.getch()
        return ch + 32 if 65 <= ch <= 90 else ch

    def outside(fn):
        c.def_prog_mode()
        c.endwin()
        try:
            return fn()
        finally:
            c.reset_prog_mode()
            win.clearok(True)
            c.flushinp()

    def move(i, ch, total, rows):
        delta = {
            c.KEY_UP: -1,
            c.KEY_DOWN: 1,
            ord("j"): 1,
            ord("k"): -1,
            c.KEY_PPAGE: -rows,
            c.KEY_NPAGE: rows,
            c.KEY_HOME: -total,
            c.KEY_END: total,
        }
        return max(0, min(total - 1, i + delta.get(ch, 0)))

    def visible(i, total, rows):
        start = max(0, min(i - rows // 2, total - rows))
        return range(start, min(total, start + rows))

    def row(y, label, selected, tag="", style=0):
        put(y, label.ljust(width), focus if selected else 0)
        put(y, tag, focus if selected else style, width - len(tag) - 2)

    def view(log):
        lines = tail(log) or ["No output recorded."]
        pos = 10**9
        while True:
            frame(log.name, "Recent output")
            data = [part for line in lines for part in textwrap.wrap(line, width)]
            rows = max(1, h - 10)
            pos = min(pos, max(0, len(data) - rows))
            for j, line in enumerate(data[pos : pos + rows]):
                put(5 + j, line)
            put(h - 3, "Up/Down  Scroll    Home/End  Jump    Esc  Back", bold)
            put(h - 2, str(log), accent)
            ch = key()
            if ch in (*BACK, *ENTER, ord("q")):
                return
            pos = move(pos, ch, len(data), rows)

    def run(steps):
        nonlocal folder, records, rc
        folder = logdir()
        records = []
        stop = False
        begin = time.monotonic()
        with tempfile.TemporaryDirectory(prefix="p2-") as tmp:
            for i, k in enumerate(steps):
                if k not in local and not auth(False) and not outside(auth):
                    records.append(
                        (k, "AUTH", None, "Administrator access cancelled. Retry when ready.")
                    )
                    break
                proc, log = spawn(k, folder, tmp)
                start = time.monotonic()
                win.timeout(130)
                c.raw()
                try:
                    while proc.poll() is None:
                        now = time.monotonic()
                        frame(
                            "Running setup",
                            f"{i + 1} of {len(steps)}   /   {duration(now - begin)}",
                        )
                        filled = int(width * i / len(steps))
                        put(5, "━" * filled + "·" * (width - filled), accent)
                        rows = max(1, h - 11)
                        for j, index in enumerate(visible(i, len(steps), rows)):
                            status = (
                                records[index][1]
                                if index < i
                                else ("RUNNING" if index == i else "Waiting")
                            )
                            row(
                                7 + j,
                                f" {index + 1:02}   " + titles[steps[index]][0],
                                index == i,
                                status,
                                ok if status == "OK" else bad if status == "FAILED" else 0,
                            )
                        put(
                            h - 3,
                            "Stopping after this step" if stop else "Q  Stop after this step",
                            alert,
                        )
                        put(
                            h - 2,
                            "  "
                            + ("|/-\\"[int(now * 8) % 4])
                            + "  "
                            + duration(now - start)
                            + "   "
                            + log.name,
                            accent,
                        )
                        if key() in (ord("q"), 3):
                            stop = True
                finally:
                    c.noraw()
                    c.cbreak()
                    win.timeout(-1)
                records.append(
                    (
                        k,
                        "FAILED" if proc.returncode else "OK",
                        log,
                        hint(log) if proc.returncode else duration(time.monotonic() - start),
                    )
                )
                if stop:
                    break
        for k in steps[len(records) :]:
            records.append((k, "SKIPPED", None, "Stopped before this step."))
        rc = int(any(r[1] != "OK" for r in records))
        c.flushinp()
        return next((i for i, r in enumerate(records) if r[1] != "OK"), 0)

    h = width = left = tab = idx = rc = 0
    selected = defaults.copy()
    mode = "choose"
    records = []
    folder = None
    while True:
        if win.getmaxyx()[0] < 18 or win.getmaxyx()[1] < 64:
            win.erase()
            try:
                win.addstr(0, 0, "Resize to 64 x 18 or larger. Q quits.")
            except c.error:
                pass
            if key() == ord("q"):
                break
            continue
        if mode == "choose":
            frame("Choose components", f"{len(selected)} / {len(order)} selected")
            x = 0
            for j, name in enumerate(groups):
                count = sum(item[0] in selected for item in sections[name])
                suffix = f" {count}/{len(sections[name])}" if width >= 70 else ""
                tabname = f" {j + 1} {name}{suffix} "
                put(5, tabname, focus if tab == j else bold, x)
                x += len(tabname) + 1
            items = sections[groups[tab]]
            rows = h - 14
            for j, index in enumerate(visible(idx, len(items), rows)):
                k, title, _ = items[index]
                tag = ("Policy" if policy else "Shortcut") if k == "x" else ""
                row(
                    7 + j,
                    (" [x]  " if k in selected else " [ ]  ") + title,
                    index == idx,
                    tag,
                    accent,
                )
            k = items[idx][0]
            block(
                h - 7,
                titles[k if k != "x" or policy else "x-shortcut"][1]
                + (" X switches mode." if k == "x" and not policy else ""),
                accent,
                3,
            )
            put(
                h - 3,
                "←/→ Tabs    ↑/↓ Move    Space Toggle    Enter Review"
                if selected
                else "Nothing selected. Press Space to add a component.",
                bold,
            )
            put(h - 2, "A  All   N  None   D  Check   P  APT preview   Q  Quit")
            ch = key()
            if ch in (ord("q"), 27):
                break
            if ch in (c.KEY_RIGHT, c.KEY_LEFT, 9, c.KEY_BTAB) or 49 <= ch <= 52:
                tab = (
                    ch - 49
                    if 49 <= ch <= 52
                    else (tab + (-1 if ch in (c.KEY_LEFT, c.KEY_BTAB) else 1)) % 4
                )
                idx = 0
            elif ch == 32:
                selected.symmetric_difference_update([k])
            elif ch == ord("x") and k == "x":
                policy = not policy
            elif ch == ord("a"):
                selected = set(order)
            elif ch == ord("n"):
                selected.clear()
            elif ch in ENTER and selected:
                steps = plan(selected)
                saved = idx
                idx = 0
                mode = "review"
            elif ch in (ord("d"), ord("p")):
                saved = idx
                idx = run(["doctor" if ch == ord("d") else "preview"])
                mode = "results"
            else:
                idx = move(idx, ch, len(items), rows)
        elif mode == "review":
            frame("Review installation", f"{idx + 1} / {len(steps)}")
            rows = h - 13
            for j, index in enumerate(visible(idx, len(steps), rows)):
                k = steps[index]
                row(
                    5 + j,
                    f" {index + 1:02}   " + titles[k][0],
                    index == idx,
                    "User" if k in local else "Admin",
                    accent,
                )
            block(h - 8, titles[steps[idx]][1], accent, 3)
            put(
                h - 5,
                "X adds a machine-wide Chromium policy."
                if "x" in steps
                else "Only listed components and their dependencies will run.",
                alert,
            )
            put(h - 3, "I  Install    Up/Down  Inspect    Esc  Edit    Q  Quit", bold)
            put(
                h - 2,
                "Administrator prompts appear outside this menu."
                if set(steps) - local
                else "No administrator access required.",
            )
            ch = key()
            if ch == ord("q"):
                break
            if ch in BACK:
                mode = "choose"
                idx = saved
            elif ch == ord("i"):
                idx = run(steps)
                mode = "results"
            else:
                idx = move(idx, ch, len(steps), rows)
        else:
            retry = [r[0] for r in records if r[1] != "OK"]
            done = [r[0] for r in records if r[1] == "OK"]
            signin = "accounts" in done
            frame(
                "Needs attention" if retry else "Complete",
                f"{len(done)} / {len(records)} successful",
            )
            rows = h - 13
            for j, index in enumerate(visible(idx, len(records), rows)):
                k, status, log, msg = records[index]
                tag = f"{msg}    OK" if status == "OK" else status
                row(5 + j, "  " + titles[k][0], idx == index, tag, ok if status == "OK" else bad)
            k, status, log, msg = records[idx]
            info = "  ".join(guidance(done)) or "Press Enter to inspect the output."
            if k == "preview" and log and status == "OK":
                info = "Press Enter to inspect both APT simulations. The groups may share dependencies."
            block(
                h - 8,
                msg if status != "OK" else info,
                bad if status != "OK" else ok,
                3,
            )
            put(h - 5, "~/" + str((log.parent if log else folder).relative_to(Path.home())), accent)
            put(
                h - 3,
                "Enter  Log   Esc  Menu   Q  Quit"
                + ("   R  Retry" if retry else "")
                + ("   S  Sign in" if signin else ""),
                bold,
            )
            put(h - 2, "Up/Down  Select a step")
            ch = key()
            if ch == ord("q"):
                break
            if ch in BACK:
                mode = "choose"
                idx = saved
            elif ch in ENTER and log:
                view(log)
            elif ch == ord("r") and retry:
                old = records
                run(retry)
                replacements = {r[0]: r for r in records}
                records = [replacements.get(r[0], r) for r in old]
                idx = next((i for i, r in enumerate(records) if r[1] != "OK"), 0)
            elif ch == ord("s") and signin:
                outside(login)
            else:
                idx = move(idx, ch, len(records), rows)
    return rc, folder


def main():
    if (
        "-h" in args
        or "--help" in args
        or (not args and (not tty or os.getenv("TERM", "dumb") == "dumb"))
    ):
        print("""P2  /  Ubuntu workstation setup

  bash p2-setup.sh                         Open the interactive menu
  bash p2-setup.sh --list                  Show component names
  bash p2-setup.sh --dry-run [components]  Print the plan without changes
  bash p2-setup.sh [--verbose] components  Run directly without review

  install       Default workstation setup
  flatpak       Optional Flatpak CLI and system-wide Flathub
  desktop       Desktop bundle including Chromium, X and favorites
  apps          App bundle including CLIs, Tailscale and favorites
  instructions  Refresh agent instructions
  preview       Simulate the default Ubuntu package groups
  doctor        Check this workstation
  login         Open the sign-in guide

Example   bash p2-setup.sh t3-nightly discord
Defaults  P2_X_POLICY=0 uses a shortcut. P2_EXTRAS=0 omits extra extensions.
Logs      ~/.local/state/p2-setup/run-*/   (quiet mode only)""")
        return 0
    if args == ["--list"]:
        for group, items in sections.items():
            print(group)
            for k, name, _ in items:
                print(f"  {'gnome' if k == 'desktop' else k:<18} {name}")
        print("  x-shortcut         X without a new policy")
        return 0
    if os.getuid() == 0:
        sys.exit("Run as your desktop user. The installer invokes sudo when needed.")
    if not args:
        code, folder = c.wrapper(interface)
        if folder:
            print("  P2  /  Latest logs  " + str(folder))
        return code
    verbose = "--verbose" in args
    dry = "--dry-run" in args
    names = [a for a in args if a not in ("--verbose", "--dry-run")]
    if not names and not dry:
        sys.exit("Choose a component or install. See --help.")
    bundles = {
        "install": plan(defaults),
        "desktop": plan(
            defaults & {"desktop", "files", "extras", "x", "browser", "dock"}
        ),
        "apps": plan(
            defaults
            & {
                "discord",
                "spotify",
                "claude-desktop",
                "t3-nightly",
                "chatgpt",
                "claude",
                "agy",
                "tailscale",
                "dock",
            }
        ),
        "gnome": ["desktop"],
        "check": ["doctor"],
        "instructions": ["workstation_instructions"],
        "signins": ["accounts"],
        "login": ["accounts"],
        "x": plan({"x"}),
    }
    steps = list(
        dict.fromkeys(k for name in names or ["install"] for k in bundles.get(name, [name]))
    )
    if "dock" in steps:
        steps.remove("dock")
        steps.append("dock")
    for k in steps:
        if k not in titles:
            sys.exit(f"Unknown component {k!r}. See --list or --help.")
    if "x" in steps and "x-shortcut" in steps:
        sys.exit("Choose one X mode.")
    if dry:
        for i, k in enumerate(steps, 1):
            print(f"  {i:02}  {titles[k][0]}")
        return 0
    code = line_mode(steps, verbose)
    if not code and (set(names) & {"login", "signins"} or ("install" in names and tty)):
        return login()
    return code


try:
    sys.exit(main())
except KeyboardInterrupt:
    sys.exit(130)
except (OSError, c.error) as e:
    sys.exit(f"P2 setup failed. {e}")
P2_INTERFACE
