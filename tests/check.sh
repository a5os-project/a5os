#!/usr/bin/env bash
# Check, build and exercise the packages in disposable Debian 14 roots. Run as
# an ordinary user with rootless Podman. Installs nothing on this machine.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
(( EUID )) || { echo 'Run the checks as an ordinary user.' >&2; exit 1; }
staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT
mkdir "$staging"/{build,logs}
if [[ -n ${A5OS_TEST_MANIFEST:-} ]]; then cp "$A5OS_TEST_MANIFEST" "$staging/build/expected"; fi
packages/components.py
tests/debian/images check >/dev/null
declare -A jobs=()
start() { "${@:2}" >"$staging/logs/$1" 2>&1 & jobs[$1]=$!; }
finish() {
    local name failed=0
    for name in "${!jobs[@]}"; do
        if wait "${jobs[$name]}"; then
            tail -1 "$staging/logs/$name"
        else
            failed=1
            printf '\n%s failed\n' "$name" >&2
            tail -n 60 "$staging/logs/$name" >&2
        fi
    done
    jobs=()
    return "$failed"
}
# These share no files or services. Only the build needs the network.
start source env A5OS_TEST_CPUS=4 A5OS_TEST_MEMORY=3g tests/debian/run bash tests/debian/static
start grub env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=1g bash tests/grub.sh
start stop bash tests/session-stop.sh
start shutdown bash tests/shutdown.sh
start splash env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=1g tests/debian/run --root bash tests/splash.sh
start browser env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=3g tests/debian/run --root bash tests/browser.sh
start kernels env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=1g tests/debian/run --root bash tests/nvidia-kernels.sh
start agents env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=3g tests/debian/run --fuse bash tests/agent-defaults.sh
start clients env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=1g tests/debian/run bash tests/agent-tools.sh
start updates env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=2g tests/debian/run --root bash tests/security-updates.sh
start build tests/debian/run --online --volume "$staging/build:/staging" bash tests/debian/build
finish
start packages bash tests/packages.sh "$staging/build/dist" "$staging/build/next/dist"
start btop env A5OS_TEST_CPUS=2 A5OS_TEST_MEMORY=1g tests/debian/run --root --volume "$staging/build/dist:/dist:ro" \
    bash -c 'bash tests/top-package.sh /dist/a5os-apps_*_amd64.deb'
finish
echo 'Checks passed.'
