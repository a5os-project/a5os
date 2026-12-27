# GDM-free desktop validation, 2026-12-27

The candidate is for VM testing. The normal A5OS release remains separate.
The trial used Canonical's signed Ubuntu 26.10 amd64 cloud image with the
full ubuntu-desktop 1.577 package, including the GNOME 51 Ubuntu session.
Optional browser, mail, crash dump and telemetry packages were omitted. The
QEMU Q35 guest had four virtual CPUs, 6 GiB RAM, standard VGA, an isolated
disk and a synthetic local account. It ran kernel 7.3.0-23-generic, GNOME
Shell 51.0-2ubuntu3, greetd 0.10.3 and Cage 0.3.1. No personal session or
keyring was used. Keyring checks read only the test collection's Locked flag.

## Results across the testing revisions

- Stock GDM login established a working Wayland session and unlocked the
  login collection. Installing the session pair with GDM selected retained
  that selection. After selecting greetd, removal of gdm3 removed only it
  and Ubuntu's two desktop metapackages. A simulated autoremove proposed
  zero removals. The complete eight-package build then installed in the VM.
- The guest rebooted from the greeter's confirmation prompt, opened the
  A5OS sign-in screen on VT7 and started the Ubuntu Wayland desktop through
  a5os-greetd. The Ubuntu Shell unit, graphical session and A5OS Welcome
  ran. The existing login collection unlocked. Logout returned to greetd.
- Locked account login and incorrect input failed. Terminating the greeter
  produced a fresh prompt without a user session. The Danish physical
  layout produced æøå in username entry. Switching back restored US input.
  At 1920×1440 the scale control produced a centered 2× prompt. At 1280×800
  it suggested large text. F4 started Speech Dispatcher. Physical sound
  output was not available.
- Super+L opened directly on the password prompt over the desktop wallpaper.
  Killing the active PAM helper left LockedHint=yes. Correct input with an
  expired account still failed. Escape cleared partial input. After restoring
  account validity, a correct response returned to the same session.
- Deep sleep and wake kept the session locked. A wrong password after
  resume failed and the correct one unlocked. Power-off **after suspend**
  subsequently panicked in kernel shutdown after systemd reached poweroff.target.
  A separate, stock GDM snapshot reproduced the same failure on the same
  kernel and VGA device. A normal cold-boot greeter power-off succeeded.
  The cause of the post-suspend failure remains open.
- A package upgrade retained greetd and the session-base relationships.
  On a separate snapshot, reinstalling gdm3 and both Ubuntu desktop packages,
  reselecting GDM and rebooting restored a working gdm-password Wayland
  login and unlocked keyring. No A5OS Shell overlay was active in that session.

The final 0.8.0+ubuntu26.10.1+dm3 revision upgraded over dm2 with no
removals and no pending dpkg configuration. A reboot started greetd with
Cage in extend mode. Ctrl+Alt+F3 reached the recovery console and
Ctrl+Alt+F7 restored the greeter. A fresh login opened the Wayland desktop
and unlocked the keyring. With a 12-second idle timeout and zero lock delay
for the synthetic account, logind reported both IdleHint and LockedHint set.
Wake displayed the password field immediately. A valid response cleared
the lock in the original session. After adding a second local account,
logout returned to username entry. F2 cancelled that account's prompt
and the original account signed back in with its keyring unlocked.

## Authentication review

The PAM account message `setuid failed: Operation not permitted` had journal
priority 7 (debug). Linux-PAM 1.7.0's pam_unix account path in
`modules/pam_unix/pam_unix_acct.c` attempts to become root before calling
the expiry helper. The check continues for unprivileged callers. The guest
journal separately confirmed account expiry and the shield stayed locked.
The helper remains unprivileged. No PAM checks were removed or suppressed.

The helper accepts a bounded, single secret response on a pipe for its own
UID. The frontend and helper disable process dumps. The Shell adapter
requires an active locked dialog and the current attempt, cancels timed-out
children and ignores stale completions. Tests cover launch failure, broken
pipes, duplicate submissions, cancellation, timeout, policy denial, stale
dialogs and destruction. The desktop depends on the integrity of the user
session, GNOME Shell, its extensions and the private overlay. This engineering
review does not establish resistance to a compromised desktop. Independent
review of those assumptions and the PAM integration remains required.

## Automated checks and limits

The component suite covers format, Clippy, 12 Rust tests, five Python/GJS
checks, ShellCheck, repeatable Debian builds, installed payloads, simulated
APT resolution and isolated GTK interaction at 1280×720 and 360×480.
The diskless KVM test exercised real greetd and pam_unix. A two-output
headless Cage test reproduced a teardown crash in last-output mode, even
without the greeter. Extend mode with an explicit single active display
passed output switching, 2× scale, reset and clean exit. This test exercises
the compositor protocol. Real monitor hotplug and physical GPUs still need
testing. The testing-set check also resolved an empty APT status database
without gdm3 or either Ubuntu desktop metapackage.

The parent checkout's integration suite encountered the existing downgrade
guard because installed A5OS 0.9.3 was newer than the checkout's 0.8.0.
A disposable source copy using a newer test version reached the rootless
offline stage, which expects Ubuntu Dock at its stock location. The existing
A5OS installation has already diverted it. That suite remains incomplete.
The guest trials used the local Debian packages, without signing, publishing,
running the regular transformation or building installation media.
