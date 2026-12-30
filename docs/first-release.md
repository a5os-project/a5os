# First Debian release checklist

A5OS 0.19 uses Debian 14 (forky). [Platform decisions](debian.md) and
[release procedures](updates.md) apply to each candidate. The signed update
channels and the public installer are separate releases.

**Scope:** amd64 desktops and laptops with UEFI, a whole disk or free space beside
another system, optional disk encryption, local accounts with password sign-in, and the desktop agent
features. A5OS installs from the ISO only. There is no converter and no upgrade
from 0.18, so moving means backing up and reinstalling.

## Settled

- [x] Distribution. Debian allows derivatives to ship its packages.
- [x] Scope covers desktops and laptops, with encryption in the installer.
- [x] A5OS sign-in is the only display manager. No GDM fallback, and no GDM
  retirement, because nothing is converted.
- [x] The desktop refuses to run without a working lock screen.
- [x] The 0.18 update suites have been retired.

## Build

- [ ] **1. A full package set** builds on forky and passes its own tests.
- [ ] **2. Sign-in and lock** match Debian's GNOME Shell, with the reviewed
  fallback copies taken from the same version.
- [ ] **3. An ISO from Debian alone**, with dracut unlocking encrypted disks.
- [ ] **4. Agent features** merge after 1 to 3 pass.
- [ ] **5. Update channels** `forky-testing` and `forky-stable`, never offered
  to Ubuntu machines.

## Verify in virtual machines

Each candidate gets all of these. A changed file means starting again. One
command runs the checks in separate guests, one at a time:

```sh
agent-job tests/release/verify.py CANDIDATE OUTPUT --previous OLD_CANDIDATE all
```

Name a check instead of `all` to run it alone. The duration of each ends up in
its log. `--previous` is what `upgrade` and the power cuts start from. They stop
if the new candidate does not have a higher version.

- [ ] **6. Installs.** Plain and encrypted. US, Danish and Russian keyboards,
  with a symbol in each passphrase. Offline. Chinese input.
- [ ] **6a. Old data is gone after encrypting.** `discard` plants markers across
  the whole disk before the installation and looks for them afterwards. This
  proves that the installer asks. A real SSD decides itself what it erases, and
  hard disks cannot do it at all.
- [ ] **7. Encrypted disks over time.** Wrong passphrase, `~` and `^` on a
  layout with dead keys, a long wait at the
  prompt, a rebuilt boot image, a kernel update and a changed passphrase. The
  recovery key from setup still unlocks after all of them.
- [ ] **8. Sign-in and lock.** A session started without the A5OS lock screen is
  refused. Two accounts, wrong password, Escape, idle lock,
  sleep and wake, and a GNOME Shell version nobody has reviewed.
- [ ] **8a. Locking again while unlocking.** The independent review found that a
  lock request about 250 ms after a correct password was lost. A laptop closed at
  that moment woke up open. `relock-lock`, `relock-suspend` and `relock-lid` ask
  0 to 600 ms after unlocking, with animations forced on. Software rendering
  turns them off, which hid this from every earlier test. The check must fail on
  a build without the fix before a pass counts.
- [ ] **9. Updates.** From one candidate to the next through Settings, along
  with Debian's own updates, then restart and sign in.
- [ ] **9a. Security fixes install themselves.** `updates` offers one fix that
  looks like Debian's security archive and one ordinary update. Only the first
  may install. Turning it off in Settings is respected.
- [ ] **9b. Silence is reported.** After three days without a successful check the
  person at the computer sees a warning. After two days, nothing.
- [ ] **10. Recovery.** A broken update repaired from the console.
- [ ] **11. Defaults.** Browser updates, file dialogs, printing, accessibility.
- [ ] **11c. NVIDIA without a working driver.** The proprietary driver is
  installed by default for supported cards, also offline from the ISO. In a VM
  there is no such card, so test the fallback: with the driver installed but
  unable to load, startup, the passphrase prompt, sign-in and the desktop still
  work. Also check that computers without an NVIDIA card get no driver, and what
  an unsupported card reports. The real card comes with the dual boot.
- [ ] **11a. Agent permissions.** Refusing, closing and ignoring a prompt all
  deny. A sandboxed agent cannot reach the desktop, files or network it was not
  given. Test on Debian's own kernel, against the claims its authors write down.
- [ ] **11b. Unattended updates.** The updater's own command moves every A5OS
  package, with nothing kept back, on a system from the previous release.

### Results

Build 3 passed 28 of 29 release scenarios. The remaining failure was automatic
Pinyin selection. The two dual-boot runs passed 24 and 32 checks. Build 3.1
then delivered the top bar and Calendar through APT. These results belong to
those exact builds.

Build 3.2 at `9a56ea165` passed all 29 scenarios across the initial runs
and targeted reruns. The private ISO covered 23 scenarios. The upgrade
and five interrupted updates used the same packages on copies of a
Build 3.1 VM. Both dual-boot installations preserved the other system.
A fresh Simplified Chinese account switched to Pinyin with Super+Shift+Space
and typed 你好 offline.

The tests now recognize the Starship console, a truncated notification
title and variable spacing in a prompt. The double interruption passed
with fewer VMs running. An encrypted recovery restart timed out once at
the splash screen and passed on a fresh VM with the same timeout. The
restart delay below may explain it. These are VM results.
Recheck the offline NVIDIA tools on the release image and complete the
hardware and distribution checks before publishing.

| Candidate | Passed | Failed |
| --- | --- | --- |
| 0.19.0-1-17adc042, 30 December 2026 | `plain` `ru` `discard` `lifetime` `accounts` `updates` `kernel` `relock-lock` `relock-suspend` `relock-lid` | `dk`: text consoles can keep US keys |
| 0.19.0-2-09ab34ec, 30 December 2026 | 21 of 24. `relock-suspend` `relock-lid` `relock-lock` `recovery` `session-end` only after corrections to the checks themselves | `power-cut-base` `power-cut-greeter`: a watching service gives up. `chinese`: known, 11d. Outside the checks: GNOME can switch Lumen off |

Second candidate:

- **GNOME switched off the user's extensions** after a computer was shut down 45
  seconds after sign-in. Lumen and the lock decoration were gone at the next start.
  Shell hangs if Xwayland goes first, systemd kills it after 5 seconds, and GNOME
  takes that for a crash. It needs the first minute of a session. Rare on a computer
  with enough memory: 1 in 11 at 3 to 5 seconds after sign-in, none in about 40 later than
  that or with an X11 program open. A third candidate follows because of it. The
  natural checks `early-off`, `early-reboot` and `early-logout` pass here too, so only
  `early-slow-off` and `early-slow-logout`, which force it, prove the guard.
- **Some restarts took 90 seconds longer.** 2 of 18 from the desktop, at 95 and about
  90 seconds, one more at 13. On Build 3.3 one of 33 took 92 seconds, and the console
  named the cause: `systemd-shutdown` waited for `brltty`, the braille service.
  Debian's unit is never stopped at shutdown, and brltty can miss its own wake-up
  while it ends. A5OS now stops it like other services, with a limit of 3 seconds.
  `tests/shutdown.sh` and `tests/restart-vm.py` force the fault. In 69 random
  restarts with the fix brltty never ran until the end. The 13 seconds are not
  explained.
- **`systemd-hostnamed` could cost 90 seconds too.** Seen once in 102 restarts,
  after the host had frozen the virtual machine for a minute. The service was ending
  because nobody used it, and waited for D-Bus without a limit when the restart
  began. The fault is in systemd. A5OS now stops it after 10 seconds, shown in a
  container with a frozen D-Bus and not yet in a restart of the whole system. Virtual
  machines on an overloaded computer can also need minutes by themselves, so read the
  journal before blaming a restart on A5OS.
- **A restart in the first seconds after sign-in can wait 60 seconds.** GNOME gives
  every part of the session one second to answer. If its power service is still
  starting, a dialog counts down from 60, with a button to restart at once.
- `a5os-shell-check` checked the lock's files while the repair after a power cut
  was replacing them, failed and stayed off until the next start. Two of five power
  cut checks. The updates themselves finished in all five.
- Fixed since the first candidate, each proven by a check that failed there:
  `dk`, `dead-keys`, both interrupted updates and the crash of GNOME at sign-out.
- `upgrade` used the real packages of both candidates. The automatic updater kept
  back four of them because of new packages from Debian, and said so. That was
  accepted for this step only. `apt full-upgrade` installed everything.
- The dual boot runs belong to the installer team: `0.19.0-2-09ab34ec.RESULTS.txt`.

What the first candidate's results left open:

- The checks added later the same day found two more faults in this candidate.
  `dead-keys`: setup accepts a passphrase after leaving out `~`, æ, ø or å, so the
  disk no longer opens with what was typed. `power-cut-base` and
  `power-cut-greeter`: after losing power in the middle of an update, neither
  A5OS updates nor Debian's security fixes install again without a terminal.
  With `a5os-updates-resume.service` in the packages of this candidate, all five
  power cut checks pass: three moments, one without the update server and one with
  a second power cut during the repair. Sign-in and lock worked while it ran.
- `idle`, `recovery`, `upgrade` and `power-cut-setup` passed. The newer version
  was the same build with a higher number, so its own changes were not tested.
- `chinese` required manual input setup on that build. Build 3.2 adds Pinyin
  alongside the sign-in keyboard for Simplified Chinese installations.
- It was built before the fixes for GNOME Shell crashing at sign-out and for a
  computer that sleeps between the password and the desktop.
- `kernel` used an older signed kernel, because Debian had none newer than the
  one on the ISO.
- `relock-lock` and `relock-suspend` fail on Ubuntu Build 2.7 from 0 to 400 ms,
  so a pass counts. The same holds for `relock-lid`.
- Not run yet: an unreviewed GNOME Shell, updates through Settings, 11, 11a, 11c
  and the dual boot replica.

## Before a public release

Resolve these items before offering an image to download.

- [ ] **11d. Keyboard layouts and input sources in A5OS Settings.** Add, remove and
  switch them after installation. The automatic Pinyin setup in the installer
  covers the first sign-in. **Settings → Keyboard** edits the list. It passed
  its own checks and typed Danish and Pinyin in a private GNOME session. Tick
  this once a candidate contains the page and it works there after installation,
  also with an encrypted disk whose passphrase keeps the layout from setup.

## Verify on real computers

- [ ] **12. Desktops** with Intel, AMD and NVIDIA graphics and Secure Boot on.
  A GeForce RTX 4070 has been checked with Secure Boot off.
- [ ] **13. Laptops.** Closing the lid, battery, sleep, touchpad, brightness,
  docking, two graphics cards, Wi-Fi and Bluetooth.
- [ ] **14. Two weeks as someone's main computer** on the exact candidate. The
  test period starts with the exact image being considered for release.

## Dual boot beside an existing system

Use a disposable disk replica. Check that the installer uses only unallocated
space and leaves the other system bootable.

### On a replica in a virtual machine

`tests/release/disk.py` records a disk image and reports every difference outside
the new installation. Its own test proves that it notices a single changed byte.
The test layout uses GPT, a 1 GiB EFI partition, one
large ext4 root with A5OS 0.18, unallocated space after it, Secure Boot off.
Repeat once with Secure Boot on and once with an encrypted new system.

- [ ] **D1. Nothing else changes.** Before and after installing, compare the
  hash of the whole old root partition, every file on the EFI partition outside
  `EFI/debian`, the old GPT entries with their GUIDs, and the old firmware boot
  entries. All must match exactly.
- [ ] **D2. Both systems start**, from the firmware menu and by default, several
  times in turn. The installer does not write `EFI/BOOT`, so prove which entry
  starts the new system when the firmware forgets its settings.
- [ ] **D3. Power cut.** Stop the virtual machine without warning during each
  phase: partitioning, copying, configuring, bootloader and account. After each
  one the old system must start with D1 still true, and running the installer
  again must work and clean up only its own leftovers.
- [ ] **D4. Refusals.** Too little free space, free space in several pieces, a
  full or damaged EFI partition, an existing `EFI/debian`, a disk that changes
  between Review and F10. Each stops before writing.
- [ ] **D5. Updates on either side.** A new kernel, GRUB and shim on one system
  leave the other one starting.

### Bringing settings along

Tested with invented data in the replica, never with the user's files. The old
system is a source only.

- [ ] **D6. The old disk stays untouched.** Mount it with `ro,noload`. Plain `ro`
  still replays the ext4 journal, which writes to the disk. Check the partition
  hash from D1 again afterwards.
- [ ] **D7. What arrives and works** in a fresh account: SSH keys with private
  permissions, Git name and settings, Chromium and other app data under
  `~/.var/app`, fonts, terminal settings, dock pins and the login keyring.
  Open each app and use the data. A copied file alone proves nothing.
- [ ] **D8. What must not be copied over.** GNOME settings that name the old
  session, `monitors.xml` from other hardware, caches, sockets, lock files,
  systemd user units with old paths, and anything newer on the new side.
- [ ] **D9. Keyring and account.** The login keyring opens only with the password
  it was made with. Test the same and a different password. Test a user ID other
  than 1000.
- [ ] **D10. Repeat and stop.** Running it twice changes nothing the second time.
  Stopping halfway leaves a usable account.

### Release continuity

- [x] **D11. Offline recovery.** An encrypted backup was read back and a
  test signature verified.
- [x] **D12. Renewal.** Both channels were renewed on a disposable copy
  of the archive on Debian. Continue weekly renewal on one release machine.
  Confirm the published expiration dates separately.
- [ ] **D13. Source availability.** Before retiring a host, verify a working
  replacement for all distributed sources, signed inventories and notices.

## Security

- [ ] **15. Independent review** of sign-in, the lock screen, disk encryption
  and agent permissions, by someone who wrote none of it.
- [x] **16. Signing key backup** in an encrypted file on separate media, tested.
- [ ] **17. Daily alerts** for upcoming GNOME Shell changes and for expiring
  update signatures.

## Release

- [x] **18. Hosting.** Both signed channels are live under `https://apt.a5os.dev/debian`.
- [ ] **18a. Media.** The image contains no Flatpaks, and its build fails if one returns. An offline installation therefore starts without a browser. Sign the final ISO checksums and verify every download.
- [ ] **19. Honest limits.** Never resizes another system, password sign-in only, no upgrade
  from 0.18. Offer a backup app or recommend one, since moving depends on it.
- [ ] **20. Say that forky is unfinished.** Debian freezes on 15 March, 15 April
  and 15 May 2027 and has not released it yet. Until then packages can still
  change in larger steps. Publish 0.19 as a preview, and as the daily driver
  release once the freeze settles and everything above passes.
- [ ] **21. Support.** Name who answers bug and security reports.
- [ ] **22. Publish** the tested files after the user approves.

## Notes for the security reviewer

Written by the author of the lock fallback and the installer encryption. These
are the assumptions I trust least. **Confirmed** means I checked the code.
**Untested** means nobody has tried it.

### Sign-in and lock screen

1. **A session without the overlay never locks.** Confirmed. GNOME's own
   `canLock()` asks GDM for its version and returns false without it, so the
   Shell creates no lock screen. The overlay arrives through
   `EnvironmentFile=-%t/a5os-greeter/shell.env`, and the leading `-` makes a
   missing file acceptable. A session started any other way than through A5OS
   sign-in runs unlocked, without a warning. The written rule is now to fail closed. Check
   that the code does.
2. **The fallback mixes versions.** For an unknown GNOME Shell, eight reviewed
   modules run against everything else from the new version. Their imports, such
   as `gdm/authList.js`, `ui/shellEntry.js`, `ui/layout.js` and `ui/lightbox.js`,
   are not reviewed or frozen. My test renamed symbols in an otherwise identical
   Shell. A Shell that really is newer is untested.
3. **The fallback can hide a security fix.** If Debian repairs one of the eight
   modules, A5OS keeps running the old copy until its next update. Only the
   journal says so. The daily health check is the sole reminder.
4. **Nothing proves at runtime that locking works.** The launcher compares files
   and starts the desktop. It never asks the running Shell.
5. **Files are checked before they are used.** A package upgrade between the
   check and the start of GNOME Shell is not covered.
6. *Dropped.* GDM retirement left with the converter.

### Disk encryption

7. **Old data survives.** Fixed since for whole disks, see 6a. Free space beside
   another system and disks without discard need their own answer. Originally: The installer removes signatures but does
   not discard or overwrite the disk before creating the container. Files from
   an earlier unencrypted system stay readable in unused areas. `blkdiscard`
   before `luksFormat` would help on most SSDs, without a guarantee.
8. **Dead keys can lock someone out.** The installer accepts `~`, `^` and a
   backtick typed as a dead key followed by Space. Danish and many other layouts
   work that way. Whether the startup prompt and sign-in compose them the same
   way is untested. I only tested `+` on a Danish keyboard.
9. **Weak passphrases.** Fixed since. Setup estimates how many guesses a passphrase
   takes and compares it with the login, the name and the computer. It knows only
   English words. Of other languages it refuses single words, but not a well-known
   sentence.
10. **The boot files are not protected.** Secure Boot does not cover the
    initramfs on `/boot`. Someone with repeated access can replace it and
    capture the passphrase. The guide says so. The installer screen does not.
11. **Argon2 is tuned on the machine during setup.** Unlocking after moving the
    disk to a computer with much less memory is untested.
12. **Memory hygiene is best effort.** Setup clears every block up to 64 KiB when it
    frees it, which covers the strength estimate and the screen. Copies in the
    terminal, pipes and the kernel are not cleared. The terminal library also keeps
    the last key presses, with the passphrase, until the computer powers off.
12a. **The recovery key exists once, on paper.** Setup checks two of its eight groups.
    A mistake in the others shows only when someone needs the key.

### Updates and operations

13. **Automatic updates skip anything that needs a new package.** That nearly
    kept the Build 2.7 sign-in fix from the computers that needed it. Treat a
    "kept back" package as a failed release.
14. **Review signing key protection** separately from the release archives.
    Keep recovery media offline and verify a local test signature.
15. **Alerts depend on GitHub**, which pauses scheduled jobs in a repository
    without activity for 60 days.

The agent features need the same treatment from their authors before review.
