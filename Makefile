# Run from a dedicated checkout. No target installs packages on the host.
SHELL := /bin/bash
.SHELLFLAGS := -euo pipefail -c
.NOTPARALLEL:
.PHONY: help quick build desktop greeter windows check candidate vm installer-preview

help:
	@echo 'quick  build  greeter  desktop  windows  check  candidate  vm BASE=...  installer-preview'
	@echo 'See docs/development.md for the test and promotion workflow.'

quick:
	/usr/bin/python3 -I tests/idle-check.py
	/usr/bin/python3 -I tests/terminal.py packages/a5os-desktop/usr/share/a5os/terminal.py
	bash -n a5os
	bash tests/dracut-nvidia.sh
	gjs -m tests/greeter.js
	/usr/bin/python3 -I tests/nvidia.py packages/a5os-desktop/usr/share/a5os/nvidia.py
	cargo test --workspace --locked --manifest-path apps/Cargo.toml
	cargo test --locked --manifest-path installer/Cargo.toml
	cargo test --locked --release --manifest-path lumen/Cargo.toml --workspace

build:
	./a5os build
	cd dist && sha256sum --check SHA256SUMS
	bash display-manager/tests/testing.sh

greeter:
	bash display-manager/tests/check.sh
	bash tests/greeter/preview.sh normal 1440x900
	bash tests/greeter/preview.sh narrow 1024x600
	bash tests/greeter/preview.sh multiple 1280x720 1

# Focused Wayland fixtures exercise the source without installing packages.
windows:
	bash tests/controls/check.sh
	bash tests/prompts/check.sh
	bash tests/drives/check.sh
	bash tests/errors/check.sh
	bash tests/overview/check.sh
	bash tests/tiling/session.sh
	bash tests/switcher/session.sh
	bash tests/osd/check.sh
	bash tests/power/session.sh
	bash tests/lock/preview.sh
	bash tests/lock/preview.sh --desktop

desktop: build greeter
	bash tests/lumen-default.sh
	bash lumen/tests/actions.sh
	bash tests/harbor-default.sh
	bash tests/file-portal.sh
	bash tests/screen-capture-default.sh
	bash tests/flow-default.sh
	bash tests/apps-default.sh
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-settings --config "target.'cfg(unix)'.runner = '$(CURDIR)/apps/settings/tests/services.sh'" desktop_bindings -- --ignored
	cargo test --locked --manifest-path apps/Cargo.toml -p a5os-settings --config "target.'cfg(unix)'.runner = '$(CURDIR)/apps/settings/tests/wifi.sh'" wifi_dialogs -- --ignored

check: quick desktop
	bash display-manager/tests/selection.sh
	A5OS_TEST_MANIFEST="$(CURDIR)/dist/SHA256SUMS" bash tests/check.sh

# Archive the exact tested bytes from dist, recording only this release's files.
candidate: check
	@version=$$(./a5os version); cd dist; dest="$$version"; \
	staged=$$(mktemp -d .candidate.XXXXXX); trap 'rm -rf -- "$$staged"' EXIT; \
	cp SHA256SUMS "$$staged"; awk '{print $$2}' SHA256SUMS | xargs -r cp -t "$$staged" --; \
	(cd "$$staged" && sha256sum --check SHA256SUMS); \
	if [[ -e "$$dest" ]]; then cmp SHA256SUMS "$$dest/SHA256SUMS" && (cd "$$dest" && sha256sum --check SHA256SUMS) || \
	    { echo 'Existing candidate differs. Increase VERSION before rebuilding.' >&2; exit 1; }; \
	else mv -T "$$staged" "$$dest"; fi; echo "Candidate ready in dist/$$dest"

# Boot a disposable UEFI guest with a read-only 9p share of one candidate.
vm: export A5OS_VM_BASE := $(BASE)
vm:
	@base="$${A5OS_VM_BASE:?Set BASE to a powered-off Ubuntu 26.10 qcow2 disk}"; \
	[[ -f "$$base" && "$$base" != *,* && "$$PWD" != *,* ]]; \
	share="$$PWD/dist/$$(./a5os version)"; (cd "$$share" && sha256sum --check SHA256SUMS); \
	work=$$(mktemp -d); trap 'rm -rf -- "$$work"' EXIT; \
	cp /usr/share/OVMF/OVMF_VARS_4M.fd "$$work/vars.fd"; \
	qemu-system-x86_64 -name 'A5OS test' -machine q35,accel=kvm -cpu host -smp 4 -m 8192 \
	  -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
	  -drive if=pflash,format=raw,unit=1,file="$$work/vars.fd" \
	  -drive if=virtio,format=qcow2,snapshot=on,file="$$base" -vga virtio -nic user,model=virtio-net-pci \
	  -virtfs local,path="$$share",mount_tag=a5os,security_model=none,readonly=on

installer-preview:
	cargo run --manifest-path installer/Cargo.toml --locked --release -- --preview
