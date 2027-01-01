# Running Spantry

Spantry runs as one systemd service in a Debian container of its own. It is one binary and one SQLite file. Other machines reach it over the tailnet only: `tailscale serve` adds HTTPS and passes requests to the service, which listens on the container's own address 127.0.0.1:7878.

## What the container needs

- Debian 13 on x86-64, with systemd, `curl`, `ca-certificates` and `tzdata`. In an LXC container, the service's sandbox needs the `nesting` feature.
- 256 MB of memory and 2 GB of disk are plenty.
- Tailscale, logged in, with HTTPS certificates enabled for the tailnet.
- Outbound HTTPS to `api.anthropic.com`, for reading receipts. Nothing inbound except over the tailnet.
- A backup of the whole container, because the nightly copies of the database are on the same disk.

## Install or upgrade

Build the binary in the repository with `mise run release`. Copy `target/release/spantry` and this folder to the container, and run as root:

```
./install.sh ./spantry
tailscale serve --bg 7878
```

The script can be run again with a newer binary. It backs the database up first, replaces the binary, restarts the service and waits until it answers.

## Reading receipts

Photos of receipts are read by Claude, which needs an Anthropic API key. Put it in `/etc/spantry/spantry.env`, readable by root only, and restart the service:

```
ANTHROPIC_API_KEY=<key>
```

Without the key everything else works, and a photo is refused with the reason. Use a key of its own with a low spending limit: at list prices a receipt is estimated to cost about two öre with Haiku, and half a krona more when Sonnet has to read it again.

## Let a client in

Every program that calls Spantry has a key of its own. The command prints the key and nothing else, and it cannot be shown again, so send it straight to where it is kept:

```
spantry-admin client add home-assistant
spantry-admin client add claude --agent
spantry-admin client list
spantry-admin client remove home-assistant
```

A key made with `--agent` opens only `/mcp`. A client sends its key as `Authorization: Bearer <key>` to `https://<container>.<tailnet>.ts.net`.

## Logs, backups and restoring

`journalctl -u spantry` has one line per request: the client, the route, the status and the time it took. Refused requests are warnings. `GET /health` needs no key and answers 200 while the database works.

Every night at 03:30 the database is copied to `/var/backups/spantry`, and the newest 30 copies are kept. To restore one:

```
systemctl stop spantry
install -o spantry -g spantry -m 0600 /var/backups/spantry/spantry-<date>.db /var/lib/spantry/spantry.db
systemctl start spantry
```
