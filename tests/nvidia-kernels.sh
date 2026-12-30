#!/usr/bin/env bash
# Decide which kernel starts while NVIDIA's driver does not support a newer one.
# DKMS, dpkg-query, modinfo and update-initramfs are stand-ins. APT is real.
# Usage: tests/debian/run --root bash tests/nvidia-kernels.sh
set -euo pipefail
[[ -f /run/.containerenv && $EUID == 0 ]] || { echo 'Run in a disposable container.' >&2; exit 2; }
cd "$(dirname "$0")/.."
root=packages/nvidia/root
tool=/usr/lib/a5os/nvidia-kernels
state=/var/lib/a5os/nvidia-kernels
fail() { echo "FAIL: $*" >&2; exit 1; }
is() { [[ $2 == "$3" ]] || fail "$1: expected '$3', got '$2'"; }
bin=$(mktemp -d)
mkdir -p /usr/lib/a5os /boot/grub /etc/default/grub.d /etc/kernel/postinst.d "$bin/db"
install_tool() { sed "s|/sys/bus/pci/devices|$1|" "$root$tool" >"$tool"; chmod 755 "$tool"; }
mkdir -p "$bin/card/0000:01:00.0"
echo 0x10de >"$bin/card/0000:01:00.0/vendor"; echo 0x030000 >"$bin/card/0000:01:00.0/class"
install_tool "$bin/card"
cp $root/etc/default/grub.d/zz-a5os-nvidia.cfg /etc/default/grub.d/
rm -rf /lib/modules/* /boot/vmlinuz-* "$state"

cat >"$bin/dpkg-query" <<'EOF'
#!/bin/bash
file=$(dirname "$0")/db/${!#}
[[ -e $file ]] || exit 1
if [[ $* == *Status* ]]; then echo -n "$(<"$file")"; else read -r _ version <"$file"; echo -n "$version"; fi
EOF
cat >"$bin/modinfo" <<'EOF'
#!/bin/bash
cat "/lib/modules/$2/nvidia" 2>/dev/null
EOF
# Builds only for the kernels listed in "good".
cat >"$bin/dkms" <<'EOF'
#!/bin/bash
[[ $A5OS_NVIDIA_BUILD == 1 ]] || exit 9
echo "$7" >>"$(dirname "$0")/built"
grep -Fxq "$7" "$(dirname "$0")/good" && echo "$5" >"/lib/modules/$7/nvidia"
EOF
cat >"$bin/update-initramfs" <<'EOF'
#!/bin/bash
echo "$3" >>"$(dirname "$0")/initrd"
EOF
# What update-grub does with the drop-in files, without a real disk.
cat >/etc/kernel/postinst.d/zz-update-grub <<'EOF'
#!/bin/sh
set -eu
unset GRUB_TOP_LEVEL
. /etc/default/grub
for file in /etc/default/grub.d/*.cfg; do . "$file"; done
echo "${GRUB_TOP_LEVEL-}" >/boot/grub/top
EOF
chmod 755 "$bin"/{dpkg-query,modinfo,dkms,update-initramfs} /etc/kernel/postinst.d/zz-update-grub
export PATH=$bin:$PATH
rm -f /etc/default/grub.d/0*.cfg
echo 'GRUB_DEFAULT=0' >/etc/default/grub

package() { echo "${3:-installed} $2" >"$bin/db/$1"; }
kernel() {  # NAME [no-headers]
    mkdir -p "/lib/modules/$1/build/include"
    echo image >"/boot/vmlinuz-$1"; echo initrd >"/boot/initrd.img-$1"
    if [[ ${2-} == no-headers ]]; then rm -r "/lib/modules/$1/build"; else package "linux-headers-$1" 1; fi
}
arrive() { kernel "$@"; "$tool" hook "$1" >/dev/null; /etc/kernel/postinst.d/zz-update-grub; "$tool" settle >"$bin/log" 2>&1; }
driver() {
    rm -f /lib/modules/*/nvidia
    rm -rf /var/lib/dkms/nvidia; mkdir -p "/var/lib/dkms/nvidia/$1/source"
    package nvidia-kernel-open-dkms "$1-1"; package a5os-nvidia "$1-1+a5os1"
    "$tool" settle >"$bin/log" 2>&1
}
starts() { cat /boot/grub/top; }
protected() { apt-config dump APT::NeverAutoRemove | grep -o '"^linux-\.\*-[^"]*"' || true; }
old=7.3.11+deb14-amd64 new=7.4-amd64 newer=7.10.1-amd64
touch "$bin"/{built,initrd}; echo "$old" >"$bin/good"

kernel $old
driver 620.70
/etc/kernel/postinst.d/zz-update-grub
is 'a supported kernel' "$(starts)" ''
is 'its initrd has the driver' "$(<"$bin/initrd")" $old
[[ ! -e $state/waiting && -z $(protected) ]] || fail 'Nothing waits yet'

arrive $new
is 'a kernel without a driver' "$(starts)" /boot/vmlinuz-$old
is 'the message' "$(<$state/waiting)" $old
is 'APT protects' "$(protected)" "\"^linux-.*-7\\.3\\.11\\+deb14-amd64\$\""
grep -q "Linux $new waits for a matching NVIDIA driver" "$bin/log" || fail 'No line in the update log'
for package in linux-image-$old linux-headers-$old linux-modules-$old linux-base-$old; do
    apt-config dump APT::NeverAutoRemove | sed -n 's/.*"\(.*\)";/\1/p' | grep . >"$bin/patterns"
    grep -Eqf "$bin/patterns" <<<"$package" || fail "$package is not protected"
done
if grep -Eqf <(protected | tr -d '"') <<<"linux-image-$new"; then fail 'The waiting kernel is protected too'; fi

# Every update with a kernel runs this again. It must neither build nor talk.
: >"$bin/built"
"$tool" settle >"$bin/log" 2>&1
[[ ! -s $bin/built && ! -s $bin/log ]] || fail "A second run did something: $(cat "$bin/built" "$bin/log")"
arrive $newer
is 'a second new kernel' "$(starts)" /boot/vmlinuz-$old
if grep -q waits "$bin/log"; then fail 'The message was repeated'; fi

# The owner's choice wins, wherever it is written.
echo 'GRUB_DEFAULT=2' >/etc/default/grub.d/my.cfg; /etc/kernel/postinst.d/zz-update-grub
is 'an own GRUB_DEFAULT' "$(starts)" ''
is 'the record of it' "$(<$state/menu)" owner
echo 'GRUB_TOP_LEVEL=/boot/mine' >/etc/default/grub.d/my.cfg; /etc/kernel/postinst.d/zz-update-grub
is 'an own GRUB_TOP_LEVEL' "$(starts)" /boot/mine
rm /etc/default/grub.d/my.cfg; /etc/kernel/postinst.d/zz-update-grub
is 'back to the default' "$(starts)" /boot/vmlinuz-$old

# A new a5os-nvidia can contain the module of one waiting kernel.
printf '%s\n' $new >>"$bin/good"; : >"$bin/initrd"
package a5os-nvidia 620.70-1+a5os2
"$tool" settle >"$bin/log" 2>&1
is 'a module for the middle kernel' "$(starts)" /boot/vmlinuz-$new
is 'only its initrd is rebuilt' "$(<"$bin/initrd")" $new
is 'the message names it' "$(<$state/waiting)" $new
# A new driver supports everything. The message and the protection go away.
printf '%s\n' $newer >>"$bin/good"
driver 625.10
is 'the newest kernel returns' "$(starts)" ''
[[ ! -e $state/waiting && -z $(protected) ]] || fail 'Something still waits'
[[ -z $(ls $state/failed) ]] || fail 'An old failure is still recorded'

# Headers can be missing or arrive after their kernel.
arrive 7.11-amd64 no-headers
is 'a kernel without headers' "$(starts)" /boot/vmlinuz-$newer
echo 7.11-amd64 >>"$bin/good"; mkdir -p /lib/modules/7.11-amd64/build/include; package linux-headers-7.11-amd64 1
"$tool" settle >"$bin/log" 2>&1
is 'late headers' "$(starts)" ''

# A kernel without an initrd cannot start. A removed one no longer waits.
arrive 7.12-amd64
rm /boot/initrd.img-7.11-amd64
is 'a kernel without an initrd' "$("$tool" top 0)" /boot/vmlinuz-$newer
rm /boot/vmlinuz-7.12-amd64; echo initrd >/boot/initrd.img-7.11-amd64; /etc/kernel/postinst.d/zz-update-grub; "$tool" settle
is 'the waiting kernel was removed' "$(starts)" ''
[[ ! -e $state/waiting && ! -e $state/failed/7.12-amd64 ]] || fail 'A removed kernel still waits'

# No kernel has a driver: the newest one starts and nouveau gives a picture.
: >"$bin/good"; driver 630.1
is 'no working driver at all' "$(starts)" ''
[[ -e $state/waiting && -z $(<$state/waiting) ]] || fail 'No message without a kernel'
echo $old >"$bin/good"; driver 630.2
is 'one works again' "$(starts)" /boot/vmlinuz-$old
# Nothing is held back on a computer without the card.
install_tool /nonexistent
/etc/kernel/postinst.d/zz-update-grub; "$tool" settle >"$bin/log" 2>&1
is 'without a card' "$(starts)" ''
[[ ! -e $state/waiting && -z $(protected) ]] || fail 'A computer without the card holds a kernel back'
# A damaged helper must not break the boot menu.
printf '#!/bin/sh\nexit 1\n' >"$tool"; /etc/kernel/postinst.d/zz-update-grub
is 'a failing helper' "$(starts)" ''
echo 'NVIDIA kernel choice, message, protection and own GRUB settings passed.'
