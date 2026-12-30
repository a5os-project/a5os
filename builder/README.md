# Private A5OS package builds

Use a trusted Linux amd64 machine with Docker, systemd and SSH. The builder
has no HTTP endpoint, GitHub token or signing key. GitHub-hosted runners
handle pull requests. The private builder checks the latest push to
`a5os-project/a5os` on `main` every five minutes and queues its exact commit
once the Source workflow succeeds. A newer push can supersede an earlier
one. The host runs its installed copy of the queue scripts. Review and
deploy infrastructure changes separately.

## Run a build

Verify the SSH host key and configure the destination once per clone. The
SSH account needs access to the build directory and systemd system units.
Treat that access as administrative. Only submit commits you trust.

```sh
git config --local a5os.builder USER@HOST
make remote-build
```

This sends a Git archive of committed HEAD. The workstation's uncommitted
edits, ignored files and Git history stay local. The server serializes builds
and keeps a Cargo cache. The container runs as UID 1000 with a limit of 12
CPUs and 20 GiB of RAM. It runs `make build`. The client checks the manifest
of the thirteen packages and puts them and the log in `dist/remote/<job>/`.

For long builds or an interrupted connection, use the job ID printed at
submission. A job already started by systemd survives an SSH disconnect.

```sh
./builder/remote start
./builder/remote log JOB
./builder/remote fetch JOB
```

Omit JOB from `log` or `fetch` to select the latest queued GitHub build.
Inspect failures with `journalctl -u a5os-github-forky.service` on the builder.
Keep the job logs and artifacts you need and monitor free space. Automatic
submission stops with less than 15 GiB free. A failed revision can be
resubmitted from a trusted checkout.

## Prepare a builder

Disable any previous build timer watching `main` before enabling this one.

From a reviewed checkout on the builder, as its administrator, run

```sh
base=/srv/a5os-builder-forky
install -d -m700 "$base" "$base/jobs"
install -d -m700 -o 1000 -g 1000 "$base/cache"
install -m700 builder/github builder/run "$base/"
docker build --pull -t a5os-builder:forky - <builder/Containerfile
install -m644 builder/a5os-github-forky.{service,timer} /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now a5os-github-forky.timer
systemctl start a5os-github-forky.service
```

Refresh the image with `--no-cache --pull` to pick up Debian updates. Verify a fresh build after each change.
The build log records the image digest and Rust version. The host keeps
its own operating system.

## Distribution

Development builds remain private. Follow [release checks](../docs/updates.md#standard-release-downloads)
for the candidate, matching installer media, source and signing.
A passing GitHub workflow does not approve a release or change a channel.

The [archive service](a5os-archive.service) runs [`serve`](serve) as an
unprivileged user without network access after an
[upload](../docs/updates.md#promote-and-distribute). It verifies the pinned
certificate, both signatures, expiry, indexes and every package. The
[inventory check](check-archive.py) then requires signed source and notices for
every pool. Only then does the archive go online, in one step. A failed check
leaves the current copy in place. The release machine must still
[renew metadata](../docs/updates.md#expiry-and-recovery) before it expires.

## Private release notes

The [worker](notes-worker) runs separately from package builds. The
[workflow](../.github/workflows/release-notes.yml) puts the push boundary
in its run title. Every five minutes the worker reads the public Actions
API, saves each successful main request by run ID and checks **Source** for
the exact head. It processes up to three requests per pass. It uses a bare
Git cache and runs only the installed collector. It never checks out or
executes pushed code. No runner, inbound endpoint, GitHub token or signing
key is needed on the homelab.

Use a Linux host with Python 3.12 or newer, Git, systemd and a5proxy on
loopback port 8317. The service uses the local inference key provisioned for
the a5proxy monitor. Set `LoadCredential=key:/path/to/client-key` in the
unit for a different root-only credential. Choose a model that supports
structured Responses requests with `A5OS_NOTES_MODEL`. Install from reviewed
sources as the host administrator. Repeat after changing the worker or its
dependencies.

```sh
for file in packages/ai-notes.py packages/components.py packages/notes.py builder/notes-worker; do
    install -D -m644 "$file" "/usr/local/lib/a5os-notes/$file"
done
install -m644 builder/a5os-notes.service builder/a5os-notes.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now a5os-notes.timer
systemctl start a5os-notes.service
```

Read drafts with [builder/notes](notes) using the SSH destination above.
The SSH account needs access to the private state directory
`/var/lib/a5os-notes`. Each run keeps its request and validated result.
The latest nonempty draft remains available after maintenance pushes.
If a draft is missing, check Source and
`journalctl -u a5os-notes.service`. Requests waiting for Source are checked
again next pass, then hourly. Failed model and Git requests retry after
15 minutes. A new manual run can replay an older range. Disable processing
with `systemctl disable --now a5os-notes.timer`. Reviewed notes and package
builds continue independently.
