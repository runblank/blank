# Blank on a machine of its own

A Blank machine is one Ubuntu x86_64 computer that runs one business day and night.
The package `blank-machine-<version>-linux-x86_64.tar.gz` holds everything it needs.

## What is on a machine

| what | where | who owns it |
|---|---|---|
| the Blank server and its licences | `/opt/blank/<version>/`, with the link `/opt/blank/current` | root |
| the business folder | `/var/lib/blank/`, mode 1770 | root, group `blank` |
| the Postgres programs | `/var/lib/blank/postgres/17.12.0/` | root, readable by `blank` |
| the business | `/var/lib/blank/workspace/`, mode 0700 | `blank` |
| the first set-up's files | `/var/lib/blank-set-up/`, mode 0700 | root |
| the settings and the machine secret | `/etc/blank/server.json` and `/etc/blank/machine-secret`, mode 0640 | root, group `blank` |
| the time zone and language | `/etc/blank/environment` | root |
| the service | `blank-server.service` | root, runs as `blank` |
| the AI's programs and sign-in | `/home/blank-ai/` | `blank-ai` |
| the editors' programs | `/home/blank/` | `blank` |

The user `blank` runs the server. It may run anything as `blank-ai` through `sudo`
without a password, and it may not run anything as anybody else. The user `blank-ai`
has no `sudo` rights and reads neither the settings, the secret nor the business.
Both users have no password and no other group.

The server takes `/etc/blank/server.json` as its settings. It starts its own Postgres
from `/var/lib/blank/postgres` and keeps the business in `/var/lib/blank/workspace`.
The folder `/var/lib/blank` belongs to root with group `blank`, mode 1770, so the server
may make a folder beside its workspace for a business that moves in, but cannot rename
or swap the Postgres programs that root put into `/var/lib/blank/postgres`. Everything
root trusts from the first command lives in `/var/lib/blank-set-up`, which only root
may write.
It uses the environment in `/etc/blank/environment`. The service restarts after a few
seconds if the server ends, gets 60 seconds to stop after `SIGTERM`, and the journal
holds at most 500 MB.

The two extra commands of the server run as `blank`:

```sh
sudo -u blank /opt/blank/current/bin/blank-server copy /etc/blank/server.json
sudo -u blank /opt/blank/current/bin/blank-server restore /etc/blank/server.json
```

`copy` makes a copy while the server keeps working and succeeds only when the copy is
in the store. `restore` brings the newest copy into an empty workspace while no server
runs, and succeeds when the workspace is there or when there is no copy to bring back.

## Set up from a release

The service normally sends the first command to a new machine. The command is the file
`packaging/cloud/first-command.sh` of Blank's public repository. It is run as root with
two environment variables and a JSON request on standard input:

```sh
PACKAGE_URL=https://github.com/runblank/blank/releases/download/v0.2.0-beta.1/blank-machine-0.2.0-beta.1-linux-x86_64.tar.gz \
PACKAGE_SHA256=<the hash in the .sha256 file on the release> \
bash first-command.sh <<'JSON'
{
  "settings": { "...": "the settings file for the server" },
  "secret": "<a long random secret for this machine>",
  "time_zone": "America/New_York",
  "restore": false
}
JSON
```

The command checks the request, keeps it for root only, and starts the unit
`blank-set-up`. That unit downloads the package, checks its SHA-256, unpacks it and runs
its `set-up` with the same JSON. It retries with a longer wait each time when something
fails, and it runs again after a reboot in the middle. When it succeeds it does not run
again until another first command is sent.

The package's `set-up` can also be run directly as root with the same JSON on standard
input:

```sh
tar -xzf blank-machine-<version>-linux-x86_64.tar.gz
sudo ./blank-machine-<version>/set-up < request.json
```

The set-up creates the users and folders, installs the server and Postgres programs,
writes the settings, secret, environment, sudo rule, journal limit and service, and
starts the service. It installs the shared libraries the editors need with `apt-get`
when they are missing; when that fails it prints a line and goes on.

On a boat.dev machine it also writes `/etc/boat-exact-stop` and the pre-stop command
`/home/user/.boat/pre-stop`, which stops the service with `sudo` before the machine is
stopped.

## Update

Send the first command again with the newer release's `PACKAGE_URL` and
`PACKAGE_SHA256` and the same settings. `"secret"` may be `null` when the machine
already has `/etc/blank/machine-secret`: that secret stays as it is. A machine with no
secret yet refuses `null`. The new version is unpacked beside the old one before
`/opt/blank/current` moves to it. The previous version stays; older versions are
removed. The Postgres programs of the running version are not changed under it. When
anything changed, the service is restarted once; when nothing changed, it is left
alone.

Once a version is meant for every machine, each one gets it by itself: at night between
1 and 5 in the business's own time zone, after a fresh copy, and only while `/up`
answers `"quiet": true`. A machine that does not come up on the new version goes back to
the one it had.

### The protocol number

Apps and machines get a new version on different days, and both compare
`PROTOCOL_VERSION` in `crates/blank_protocol/src/lib.rs` for equality. Leave the number
alone for a new field, notice or call: each side skips the fields and notices it does
not know, and an app must cope with a machine that answers a new call with "unknown
method". Raise it only when an old app and a new machine really cannot understand each
other, and take two releases for it: the first teaches the machines both numbers, and
only when every machine has it does an app with the new number follow.

## Look at the log

```sh
journalctl -u blank-server
journalctl -u blank-set-up
```

The service's output goes to the journal.
