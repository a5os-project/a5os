# A5OS system prompts

GNOME Shell 51 uses the same `prompt-dialog` style for Polkit permissions,
network secrets (including Wi-Fi), keyring and encrypted volume prompts.
Only Polkit has the account section. The
[stylesheet](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/system@a5os/prompts.css)
keeps the native focus indicators, disabled actions and warning colors.
[Prompts](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/system@a5os/prompts.js)
adds the current palette class to the modal group and removes it in high
contrast. It has no connection to the agents or to individual dialogs.

GNOME 51's Bluetooth status menu has no pairing prompt. The GNOME Bluetooth
library's pairing dialog is a libadwaita widget outside Shell's stylesheet.
An application or a separate BlueZ agent supplies its own UI.

Run `agent-job bash tests/prompts/check.sh` from the checkout root. The test
stages only the prompt component and a fixture in a temporary home. It runs
headless Shell with private system and session buses and no session components.
The fixture uses Shell's modal, message, avatar and empty entry widgets to
model the Polkit and Wi-Fi layouts. It checks keyboard focus, Escape,
disabling and re-enabling the theme while a prompt is open, narrow displays,
light and dark themes, larger text and high contrast.

Inspect the images in `dist/prompts/` for wrapping, warnings and focus rings.
No passwords are entered. Live authentication, network access, device
pairing and the combined desktop extension need separate integration tests.
