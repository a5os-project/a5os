#!/usr/bin/env bash
# Check a plain source checkout without a GNOME session or a release key.
set -euo pipefail
cd "$(dirname "$0")/.."

packages/components.py
/usr/bin/python3 -I tests/components.py
for builder in a5os display-manager/scripts/build-deb packages/a5os-{apps,harbor,lumen,screen-capture}/build-deb \
    display-manager/scripts/build-base packages/{starship,cli-tools}/{fetch,stage} packages/{a5os-session,flow-torrent,sculta,xdg-desktop-portal-gnome,ghostty}/build-deb; do
    [[ -x $builder ]] || { echo "Missing or non-executable builder: $builder" >&2; exit 1; }
    bash -n "$builder"
done
./a5os version
/usr/bin/python3 -I tests/remote-builder.py
bash -n builder/run
bash -n builder/serve
/usr/bin/python3 -I tests/hosted-archive.py

for root in apps desktop a5os-ui display-manager harbor installer lumen a5snap tests/launch; do
    echo "Checking $root/Cargo.lock"
    cargo metadata --manifest-path "$root/Cargo.toml" --locked --format-version 1 \
        --filter-platform x86_64-unknown-linux-gnu >/dev/null
done

/usr/bin/python3 -I tests/release-packages.py
/usr/bin/python3 -I tests/updates.py
/usr/bin/python3 -I tests/notes.py
/usr/bin/python3 -I tests/updater.py
bash tests/suites.sh
bash tests/archive-key.sh
# Workflows only check. Publishing stays on the release machine.
if grep -rnE 'secrets\.|: write|gh release|docker push|a5os repo (publish|promote|refresh)' .github/workflows; then
    echo 'A workflow can publish' >&2
    exit 1
fi
/usr/bin/python3 -I tests/identity.py packages/a5os-desktop/usr/share/a5os/dock.py
bash installer/tests/pack-session.sh
bash tests/dracut-nvidia.sh
