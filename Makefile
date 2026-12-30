# Run from a dedicated checkout. No target installs packages on the host.
SHELL := /bin/bash
.SHELLFLAGS := -euo pipefail -c
.NOTPARALLEL:
.PHONY: help sources quick build remote-build desktop greeter windows snapshots check candidate release vm installer-preview

help:
	@echo 'sources  quick  build  remote-build  greeter  desktop  windows  snapshots  check  candidate  release MEDIA=...  vm BASE=...  installer-preview'
	@echo 'See docs/development.md for the test and promotion workflow.'

sources:
	./packages/components.py

quick: sources
	/usr/bin/python3 -I tests/frames.py
	/usr/bin/python3 -I tests/cursors.py
	/usr/bin/python3 -I tests/updates.py
	/usr/bin/python3 -I tests/notes.py
	/usr/bin/python3 -I tests/release-packages.py
	/usr/bin/python3 -I tests/updater.py
	bash tests/suites.sh
	bash tests/archive-key.sh
	/usr/bin/python3 -I tests/idle-check.py
	/usr/bin/python3 -I tests/terminal.py packages/a5os-desktop/usr/share/a5os/terminal.py
	bash -n a5os
	bash tests/dracut-nvidia.sh
	/usr/bin/python3 -I tests/boot-label.py packages/a5os-desktop/usr/share/a5os/boot-label.py
	/usr/bin/python3 -I tests/nvidia.py packages/a5os-desktop/usr/share/a5os/nvidia.py
	/usr/bin/python3 -I tests/gaming.py packages/a5os-desktop/usr/share/a5os/gaming.py
	cargo test --workspace --locked --manifest-path desktop/Cargo.toml
	cargo test --workspace --locked --manifest-path apps/Cargo.toml
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-clients searches_in_the_order_of_a_workspace -- --ignored
	cargo test --workspace --locked --manifest-path a5os-ui/Cargo.toml
	cargo test --locked --manifest-path a5snap/Cargo.toml
	bash tests/private-session.sh cargo test --locked --manifest-path harbor/Cargo.toml
	cargo test --locked --manifest-path installer/Cargo.toml
	bash installer/tests/pack-session.sh
	bash installer/tests/live-file.sh
	/usr/bin/python3 -I installer/tests/provenance.py
	/usr/bin/python3 -I installer/tests/layouts.py
	cargo test --locked --release --manifest-path lumen/Cargo.toml --workspace

remote-build:
	./builder/remote build

build:
	./a5os build
	cd dist && sha256sum --check SHA256SUMS
	bash display-manager/tests/testing.sh

greeter:
	bash display-manager/tests/check.sh

# Small disposable guests. Needs KVM and QEMU.
snapshots:
	bash tests/snapshot/run

# Focused Wayland fixtures exercise the source without installing packages.
windows: sources
	cargo build --locked --release --manifest-path desktop/tray/Cargo.toml
	bash tests/tray/check.sh
	bash tests/dictation/check.sh
	bash tests/controls/check.sh
	bash tests/prompts/check.sh
	bash tests/drives/check.sh
	bash tests/errors/check.sh
	cargo build --locked --manifest-path desktop/Cargo.toml -p a5os-broker
	cargo build --locked --manifest-path apps/Cargo.toml -p a5os-preview -p a5os-settings
	bash desktop/broker/tests/session.sh
	bash tests/agents/desktop.sh
	bash tests/agents/check.sh
	/usr/bin/python3 -I tests/agents/state.py
	bash tests/agents/control.sh
	bash tests/overview/check.sh
	bash tests/overview/startup.sh
	bash tests/shell/exit.sh
	bash tests/shell/restore.sh
	bash tests/tiling/session.sh
	bash tests/switcher/session.sh
	bash tests/osd/check.sh
	bash tests/power/prompts.sh
	bash tests/power/session.sh
	bash tests/screensaver/check.sh
	bash tests/backdrop/check.sh
	bash tests/lock/preview.sh
	bash tests/lock/preview.sh --desktop

desktop: build greeter
	bash tests/lumen-default.sh
	bash lumen/tests/actions.sh
	bash lumen/tests/ask.sh
	bash lumen/tests/gnome/ask.sh
	bash lumen/tests/home.sh
	bash lumen/tests/interaction.sh
	bash tests/harbor-default.sh
	bash tests/accents.sh
	bash tests/file-portal.sh
	bash tests/portal-isolation.sh
	bash tests/screen-capture-default.sh
	bash tests/flow-default.sh
	bash tests/apps-default.sh
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-settings --config "target.'cfg(unix)'.runner = '$(CURDIR)/apps/settings/tests/services.sh'" desktop_bindings -- --ignored
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-settings --config "target.'cfg(unix)'.runner = '$(CURDIR)/apps/settings/tests/wifi.sh'" wifi_dialogs -- --ignored
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-settings --config "target.'cfg(unix)'.runner = '$(CURDIR)/apps/settings/tests/ai.sh'" ai_page -- --ignored
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-settings --config "target.'cfg(unix)'.runner = '$(CURDIR)/apps/settings/tests/keyboard.sh'" keyboard_page -- --ignored

check: quick desktop
	bash display-manager/tests/selection.sh
	A5OS_TEST_MANIFEST="$(CURDIR)/dist/SHA256SUMS" bash tests/check.sh

# Archive the exact tested bytes from dist, recording only this release's files.
candidate: check
	@version=$$(./a5os version --public); cd dist; dest="$$version"; \
	staged=$$(mktemp -d .candidate.XXXXXX); trap 'rm -rf -- "$$staged"' EXIT; \
	cp SHA256SUMS "$$staged"; awk '{print $$2}' SHA256SUMS | xargs -r cp -t "$$staged" --; \
	(cd "$$staged" && sha256sum --check SHA256SUMS); \
	if [[ -e "$$dest" ]]; then cmp SHA256SUMS "$$dest/SHA256SUMS" && (cd "$$dest" && sha256sum --check SHA256SUMS) || \
	    { echo 'Existing candidate differs. Increase VERSION before rebuilding.' >&2; exit 1; }; \
	else mv -T "$$staged" "$$dest"; fi; echo "Candidate ready in dist/$$dest"

# Assemble the public ISO from the retained candidate and prepared media.
release: export A5OS_MEDIA := $(MEDIA)
release:
	./installer/release.py "$${A5OS_MEDIA:?Set MEDIA to the media directory from installer/image/build}"

# Boot a disposable UEFI guest with a read-only 9p share of one candidate.
vm: export A5OS_VM_BASE := $(BASE)
vm:
	@base="$${A5OS_VM_BASE:?Set BASE to a powered-off Debian 14 qcow2 disk}"; \
	[[ -f "$$base" && "$$base" != *,* && "$$PWD" != *,* ]]; \
	share="$$PWD/dist/$$(./a5os version --public)"; (cd "$$share" && sha256sum --check SHA256SUMS); \
	work=$$(mktemp -d); trap 'rm -rf -- "$$work"' EXIT; \
	cp /usr/share/OVMF/OVMF_VARS_4M.fd "$$work/vars.fd"; \
	qemu-system-x86_64 -name 'A5OS test' -machine q35,accel=kvm -cpu host -smp 4 -m 8192 \
	  -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
	  -drive if=pflash,format=raw,unit=1,file="$$work/vars.fd" \
	  -drive if=virtio,format=qcow2,snapshot=on,file="$$base" -vga virtio -nic user,model=virtio-net-pci \
	  -virtfs local,path="$$share",mount_tag=a5os,security_model=none,readonly=on

installer-preview:
	cargo run --manifest-path installer/Cargo.toml --locked --release -- --preview
