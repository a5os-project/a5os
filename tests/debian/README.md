# Disposable Debian roots

The checks run in Debian 14 containers instead of on the host. They need
rootless Podman and an ordinary user. Any Linux distribution works, because
nothing from the host's `/usr` or package database is used.

```sh
make sources                              # fetch the pinned apps for individual tests
bash tests/check.sh                         # everything
tests/debian/run bash tests/debian/static   # lint and unit tests
bash tests/grub.sh                          # one test on its own
bash tests/packages.sh dist                 # install, upgrade and remove dist/
```

| File | Purpose |
| --- | --- |
| [`Containerfile`](Containerfile) | `gnome` is a stock Debian GNOME desktop. `check` adds the build and test tools |
| [`images`](images) | Builds and names those images. The name follows the `Containerfile`, so checkouts do not disturb each other. `--refresh` rebuilds |
| [`run`](run) | Runs one command with this checkout mounted read-only and no network |
| [`target`](target) | Prepares a root with all Debian dependencies of the built packages and none of ours |
| [`transaction`](transaction) | The offline install, upgrade and removal inside that root |

`run` accepts `--online`, `--root`, `--sandbox` for tests that start
Bubblewrap and `--fuse` for tests that mount FUSE.

The target root is large. It is kept as `localhost/a5os-forky-target:HASH` and
rebuilt only when a dependency changes. Downloads and compiled dependencies are
kept in `~/.cache/a5os-tests`. Set `A5OS_TEST_CACHE`, `A5OS_TEST_CPUS` or
`A5OS_TEST_MEMORY` to change the location and limits. Remove old roots with
`podman image rm`.

A container has no firmware, boot loader installation or real login. Test
those in a virtual machine.
