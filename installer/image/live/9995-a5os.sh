#!/bin/sh
# Loaded after live-boot's own functions. Find only the medium this initramfs
# was built for, and check the console before anything on it runs.
#
# live-boot normally mounts every filesystem it can recognize until one holds
# a live image. Mounting a disk that was not shut down cleanly replays its
# journal, even read-only. Setup must not write to any disk before F10.

# Start from an ISO file on the computer's own disk, without a USB stick:
#   a5os.file=FILESYSTEM-UUID:/path/to/a5os.iso
# Copy it to memory and let go of the disk before setup looks for one.
a5os_problem ()
{
	echo "${1}" >/run/a5os-problem
	return 1
}

a5os_from_file ()
{
	a5os_uuid="${1%%:*}"
	a5os_name="${1#*:}"
	case "${a5os_name}" in
		*/../*|*/..) a5os_problem "Invalid path in a5os.file."; return 1 ;;
		/*) ;;
		*) a5os_problem "Expected a5os.file=UUID:/path."; return 1 ;;
	esac
	a5os_host=''
	for a5os_path in /sys/class/block/*
	do
		a5os_dev="/dev/${a5os_path##*/}"
		[ -b "${a5os_dev}" ] || continue
		if [ "$(blkid -p -s UUID -o value "${a5os_dev}" 2>/dev/null)" = "${a5os_uuid}" ]
		then
			a5os_host="${a5os_dev}"
			break
		fi
	done
	# The disk may still be starting. The caller tries again.
	[ -n "${a5os_host}" ] || { a5os_problem "The disk with the installer was not found."; return 1; }
	[ "$(blkid -p -s TYPE -o value "${a5os_host}")" = ext4 ] ||
		{ a5os_problem "The installer must be on an ext4 filesystem."; return 1; }
	mkdir -p /run/a5os-host /run/a5os-ram
	# noload leaves the journal alone. Plain read-only mounting replays it,
	# and that writes to the other system.
	modprobe -q -b ext4
	mount -t ext4 -o ro,noload,nosuid,nodev,noexec "${a5os_host}" /run/a5os-host ||
		{ a5os_problem "The disk with the installer cannot be read."; return 1; }
	a5os_iso="/run/a5os-host${a5os_name}"
	a5os_result=1
	if [ ! -f "${a5os_iso}" ]
	then
		a5os_problem "There is no ${a5os_name} on that disk."
	elif [ "$(blkid -p -s UUID -o value "${a5os_iso}" 2>/dev/null)" != "${a5os_wanted}" ]
	then
		a5os_problem "The startup entry belongs to another version of the installer."
	else
		a5os_need="$(($(stat -c %s "${a5os_iso}") / 1024))"
		a5os_free="$(sed -n 's/^MemAvailable: *\([0-9]*\) kB/\1/p' /proc/meminfo)"
		# Setup itself, the console and its changes need about 1.25 GiB.
		if [ "${a5os_free}" -lt "$((a5os_need + 1310720))" ]
		then
			a5os_total="$(sed -n 's/^MemTotal: *\([0-9]*\) kB/\1/p' /proc/meminfo)"
			a5os_problem "Starting from the disk needs $(((a5os_need + 1310720) / 1048576 + 1)) GB of free memory.
  This computer has $(((a5os_total + 524288) / 1048576)) GB, and $((a5os_free / 1048576)) GB of it is free.

  Start setup from a USB stick instead. That needs less memory."
		else
			printf '\n  A5OS  Copying the installer to memory, %s MB...\n' "$((a5os_need * 1024 / 1000000))" >/dev/console
			mount -t tmpfs -o "mode=700,size=$((a5os_need + 1024))k" tmpfs /run/a5os-ram &&
				cp "${a5os_iso}" /run/a5os-ram/a5os.iso && a5os_result=0 ||
				a5os_problem "The installer could not be copied to memory."
		fi
	fi
	umount /run/a5os-host || { a5os_problem "The disk is still in use."; return 1; }
	[ "${a5os_result}" = 0 ] || return 1
	modprobe -q -b loop
	modprobe -q -b isofs
	a5os_dev="$(losetup --find --show --read-only /run/a5os-ram/a5os.iso)" &&
		mount -t iso9660 -o ro,noatime,nosuid,nodev "${a5os_dev}" "${mountpoint?}" ||
		{ a5os_problem "The copy in memory cannot be opened."; return 1; }
	rm -f /run/a5os-problem
	echo "${mountpoint}"
}

find_livefs ()
{
	a5os_wanted="$(cat /conf/a5os-medium)"
	[ -n "${a5os_wanted}" ] || return 1
	for a5os_argument in $(cat /proc/cmdline)
	do
		case "${a5os_argument}" in
			a5os.file=*)
				a5os_from_file "${a5os_argument#a5os.file=}" && return
				# Only a missing disk may still appear. Name the empty
				# mount point otherwise: its check fails with the reason.
				grep -qs 'was not found' /run/a5os-problem || echo "${mountpoint}"
				return
				;;
		esac
	done
	for a5os_path in /sys/class/block/*
	do
		a5os_dev="/dev/${a5os_path##*/}"
		case "${a5os_dev}" in
			/dev/loop*|/dev/ram*|/dev/zram*|/dev/dm-*|/dev/md*) continue ;;
		esac
		[ -b "${a5os_dev}" ] || continue
		# Only read the signature. Nothing else on the computer gets mounted.
		[ "$(blkid -p -s TYPE -o value "${a5os_dev}" 2>/dev/null)" = iso9660 ] || continue
		[ "$(blkid -p -s UUID -o value "${a5os_dev}" 2>/dev/null)" = "${a5os_wanted}" ] || continue
		modprobe -q -b isofs
		mount -t iso9660 -o ro,noatime,nosuid,nodev "${a5os_dev}" "${mountpoint?}" 2>/dev/null || continue
		if [ "$(cat "${mountpoint}/.disk/a5os-installer" 2>/dev/null)" = A5OS ] &&
			[ -f "${mountpoint}/live/filesystem.squashfs" ]
		then
			echo "${mountpoint}"
			return 0
		fi
		umount "${mountpoint}"
	done
	return 1
}

# live-boot calls this with the medium mounted, before it opens the console.
Verify_checksums ()
{
	a5os_expected="$(cat /conf/a5os-console.sha256)"
	a5os_actual="$(sha256sum "${1}/live/filesystem.squashfs" 2>/dev/null)"
	[ -n "${a5os_expected}" ] && [ "${a5os_actual%% *}" = "${a5os_expected}" ] ||
		panic "The installation medium is damaged or incomplete."
}

# No shell and no bug report form. Nothing has been written at this point.
panic ()
{
	exec 1>&6 2>&7
	[ -z "${tailpid}" ] || kill "${tailpid}" 2>/dev/null
	a5os_reason="${*}"
	a5os_advice='Check the SHA-256 of the download, write it again and restart.'
	if [ -s /run/a5os-problem ]
	then
		a5os_reason="$(cat /run/a5os-problem)"
		a5os_advice='The other system still starts as before.'
	fi
	printf '\n\n  A5OS setup could not start. No disk was changed.\n\n  %s\n\n' "${a5os_reason}"
	printf '  %s\n' "${a5os_advice}"
	printf '  Press Enter to power off.\n'
	read -r _
	poweroff -f
	while :; do sleep 60; done
}
