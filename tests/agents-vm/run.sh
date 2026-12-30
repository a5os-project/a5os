#!/usr/bin/env bash
# Agent tests on Debian's own kernel, in a disposable machine. Nothing is
# installed on the host, and every host folder is shared read-only.
# Usage: run.sh prepare | rehearse [CHECK...] | boot [CHECK...]
#   prepare   build the image, the programs and the disk (slow, no VM)
#   rehearse  run the same guest script in a container
#   boot      run it in the VM. Take the team's VM lock first
# "sandbox-viewer" runs one part of the sandbox check.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
state=${A5OS_AGENTS_VM:-$HOME/Agents/debian-agents/vm}
# Teams that change the Containerfile at the same time each need a name of their own.
image=${A5OS_AGENTS_IMAGE:-a5os-agents-vm}
mkdir -p "$state"/{cargo,target}
# The guest uses the same paths, so Cargo finds everything already built.
container() { podman run --rm --memory=8g --cpus=6 -v "$state/src:/src:ro" -v "$state/cargo:/cache/cargo" -v "$state/target:/cache/target" "$@"; }
case "${1:-}" in
    prepare)
        # Test the committed files, whatever happens to the checkout meanwhile.
        # Unchanged files keep their times, so Cargo builds only what changed.
        rm -rf "$state/new" && mkdir -p "$state/new" "$state/src"
        git archive HEAD | tar -x -C "$state/new"
        "$state/new/packages/components.py"
        rsync -rlpc --delete "$state/new/" "$state/src/"
        rm -rf "$state/new"
        git rev-parse HEAD > "$state/commit"
        podman build -q --build-arg "BASE=$(tests/debian/images check)" -t "$image" tests/agents-vm
        # shellcheck disable=SC2016
        container -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target -w /src "$image" bash -c '
            set -e
            apps=(--quiet --locked --manifest-path apps/Cargo.toml)
            desktop=(--quiet --locked --manifest-path desktop/Cargo.toml)
            agent=(-p a5os-sandbox -p a5os-agent-mcp -p a5os-broker -p a5os-agent-state)
            cargo build --release "${desktop[@]}" "${agent[@]}" -p a5os-session
            cargo build --release "${apps[@]}" -p a5os-preview
            cargo build "${desktop[@]}" "${agent[@]}"
            cargo build "${apps[@]}" -p a5os-preview -p a5os-settings
            cargo test --no-run "${desktop[@]}" "${agent[@]}" -p a5os-session
            cargo test --no-run "${apps[@]}" -p a5os-actions -p a5os-clients -p a5os-settings -p a5os-player
            cargo build --release --quiet --locked --manifest-path lumen/Cargo.toml --workspace'
        box=$(podman create "$image")
        trap 'podman rm -f "$box" >/dev/null' EXIT
        podman cp "$box:/boot/." "$state/boot"
        rm -f "$state/disk.img"
        printf 'agents\n' > "$state/marker"
        podman cp "$state/marker" "$box:/etc/a5os-agents-test"
        podman cp tests/agents-vm/guest.sh "$box:/usr/local/sbin/agents-test"
        printf '%s\n' '[Unit]' 'After=multi-user.target network-online.target' 'Wants=network-online.target' \
            'SuccessAction=poweroff-force' 'FailureAction=poweroff-force' '[Service]' 'Type=oneshot' \
            'ExecStart=/bin/bash /usr/local/sbin/agents-test vm' 'StandardOutput=tty' 'StandardError=tty' 'TTYPath=/dev/ttyS0' \
            '[Install]' 'WantedBy=graphical.target multi-user.target' > "$state/agents-test.service"
        podman cp "$state/agents-test.service" "$box:/etc/systemd/system/agents-test.service"
        podman export "$box" | podman run --rm -i --network=none -v "$state:/state" "$image" bash -c '
            mkdir /root/tree && tar -x -C /root/tree && cd /root/tree &&
            mkdir -p etc/systemd/system/multi-user.target.wants &&
            ln -sf ../agents-test.service etc/systemd/system/multi-user.target.wants/ &&
            ln -sf /dev/null etc/systemd/system/serial-getty@ttyS0.service &&
            printf "/dev/vda / ext4 defaults 0 1\n" > etc/fstab && echo agents-vm > etc/hostname &&
            mke2fs -q -t ext4 -d /root/tree /state/disk.img 16G'
        ls -lh "$state/disk.img" "$state/boot" ;;
    rehearse)
        flatpak=(); if [[ -d /var/lib/flatpak/app ]]; then flatpak=(-v /var/lib/flatpak:/mnt/flatpak:ro); fi
        # Shared files belong to the test account, as they do in the VM.
        podman run -d --rm --name "$image" --userns=keep-id:uid=1000,gid=1000 --user root --systemd=always --privileged --memory=6g --cpus=6 \
            -v "$state/src:/mnt/src:ro" -v "$state/target:/mnt/target:ro" -v "$state/cargo:/mnt/cargo:ro" "${flatpak[@]}" --tmpfs /over:rw,size=1500m \
            "$image" /sbin/init >/dev/null
        trap 'podman rm -f "$image" >/dev/null' EXIT
        for ((i=0; i<60; i++)); do if podman exec "$image" systemctl is-system-running 2>/dev/null | grep -qE 'running|degraded'; then break; fi; sleep .5; done
        podman exec "$image" touch /etc/a5os-agents-test
        podman exec -i "$image" bash -s container "${@:2}" < tests/agents-vm/guest.sh ;;
    boot)
        kernel=$(find "$state/boot" -name 'vmlinuz-*' | sort -V | tail -1)
        shares=()
        for share in "src=$state/src" "target=$state/target" "cargo=$state/cargo" "flatpak=/var/lib/flatpak"; do
            shares+=(-virtfs "local,path=${share#*=},mount_tag=${share%%=*},security_model=none,readonly=on,multidevs=remap")
        done
        # Several machines can run from one state folder, so each has a log of its own.
        log=$(mktemp "$state/boot.XXXXXX")
        trap 'mv -f "$log" "$state/boot.log"' EXIT
        timeout -k 5 1500 qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp 6 -m 4096 -no-reboot -display none \
            -kernel "$kernel" -initrd "${kernel/vmlinuz/initrd.img}" -append "root=/dev/vda rw console=ttyS0 quiet systemd.show_status=no agents.checks=$(IFS=,; echo "${*:2}")" \
            -drive "if=virtio,format=raw,snapshot=on,file=$state/disk.img" -nic user,model=virtio-net-pci \
            "${shares[@]}" -serial stdio | tr -d '\r' | tee "$log" | grep --line-buffered -A90 'AGENTS-VM'
        grep -q 'AGENTS-VM RESULT PASSED' "$log" ;;
    *) sed -n '2,9p' "$0"; exit 2 ;;
esac
