# Shawk 2.0

A spiritual successor to [syshawk](https://github.com/JohannesThoren/syshawk):
a probe + server + dashboard for monitoring your own servers, with a
dashboard login gated by a host Linux group.

## Components

- `crates/common` — shared Rust types for probe<->server communication.
- `crates/probe` — collects host metrics (CPU, RAM, disk, network, top
  processes) and pushes them to the server over HTTPS. Runs as a systemd
  service on each monitored machine.
- `crates/server` — receives snapshots, stores them in Postgres/TimescaleDB,
  detects when a probe goes silent, authenticates dashboard logins against
  host Linux accounts (PAM) gated by group membership, and serves a
  REST + WebSocket API.
- `dashboard/` — Next.js dashboard: login screen, live server list,
  per-server metrics with sparkline history and a top-processes table.

## Why push, not poll

Probes push snapshots to the server rather than the server polling them.
Monitored machines only need outbound HTTPS - no inbound ports to open.
A missed heartbeat (no snapshot for 30s) marks a probe offline.

## Dashboard access control

Dashboard login authenticates against the host's own Linux accounts via
PAM (the same accounts used for SSH/console login on the machine running
`shawk-server`), and additionally requires the user to be a member of a
specific group - `syshawk` by default, overridable via `DASHBOARD_GROUP`.

This means `shawk-server` needs permission to read shadow entries, which
in practice means running it as root or granting it the `shadow` group
(e.g. via a systemd `SupplementaryGroups=shadow` directive) - same
approach as the docker-manager app.

To grant someone dashboard access on the host running the server:

```bash
sudo groupadd syshawk        # first time only
sudo usermod -aG syshawk someuser
```

**If running via Docker Compose, restart the `server` container after any
change to `/etc/passwd`, `/etc/group`, or `/etc/shadow`** - `groupadd`/
`usermod` write a new file and atomically swap it in rather than editing
in place, and Docker's per-file bind mount keeps pointing at the old
file's inode from when the container started. Until you restart, the
container won't see the change (you'll see `group does not exist on
this host` in the server logs if this happens):

```bash
docker compose restart server
```

Sessions are in-memory and cookie-based (12h expiry); restarting
`shawk-server` logs everyone out.

## Running it with Docker Compose

This is the easiest way to run the server + dashboard together, and is
close to how this is meant to be deployed on a real box.

```bash
cp .env.example .env
# edit .env: set POSTGRES_PASSWORD, ADMIN_TOKEN (openssl rand -hex 32), DASHBOARD_ORIGIN,
# DASHBOARD_GROUP, and PUBLIC_API_URL (see the comments in .env.example -
# PUBLIC_API_URL must be reachable from the *browser*, not just the
# compose network)

docker compose up -d --build
```

This starts three containers: `db` (Postgres + TimescaleDB, migrations
run automatically), `server`, and `dashboard`. The dashboard is on
`:3030`, the API on `:8088` (both bound to `127.0.0.1` by default - put
your reverse proxy in front for real access).

**Dashboard login requires the `server` container to read the host's
`/etc/passwd`/`/etc/shadow`/`/etc/group`/`/etc/pam.d`**, which
`docker-compose.yml` already mounts in read-only, plus adds the container
to the host's `shadow` group so it can actually read shadow entries. This
means `docker compose` needs to run as a user that can add that group
mapping (root, or rootless Docker configured accordingly) - same
constraint as running `shawk-server` directly, just via a bind mount
instead of `SupplementaryGroups=`.

Register a probe the same way as below, against the server's URL (from another
machine, `http://<host>:8088` needs `HOST_BIND` set).

## Upgrading from a version with the remote terminal

1. Add `DASHBOARD_ORIGIN` to your existing `.env`: the address you open the
   dashboard at, e.g. `https://syshawk.example.com`.
2. **Ports 8088 and 3030 now listen on `127.0.0.1` only.** If probes or your
   reverse proxy connect to the server's LAN or bridge address, set
   `HOST_BIND` to that address, or point the probes at the HTTPS proxy URL.
3. Update the server and dashboard, then check that snapshots still arrive.
4. On each monitored machine, pull the repo and run
   `sudo ./deploy/install-probe.sh` with no arguments; it rebuilds the probe
   and keeps the existing config. Do this soon: old probes keep sending their
   token to the removed control URL until upgraded.
5. Remove any sudo rights you gave the `shawk` user for the terminal.

## Security settings

- `DASHBOARD_ORIGIN` (required): the only browser origin the API accepts.
- `HOST_BIND` (default `127.0.0.1`): where ports 8088 and 3030 are published.
- `TRUSTED_PROXIES`: proxy IPs whose `X-Real-IP` header is trusted. The proxy
  must overwrite that header. The "login failed" log line shows the IP the
  server sees.
- The session cookie is `Secure`, so logging in over plain HTTP on a LAN
  address does not work. Use HTTPS.
- Five failed logins per username or IP block further tries for 15 minutes.

## Removing a probe

If a token leaks or a machine is retired (this also deletes its history):

```bash
curl -X DELETE https://your-shawk-server/api/probes/<id> \
  -H "X-Admin-Token: $ADMIN_TOKEN"
```

## Running it without Docker

### 1. Postgres + TimescaleDB

```bash
docker run -d --name shawk-db \
  -e POSTGRES_USER=shawk -e POSTGRES_PASSWORD=shawk -e POSTGRES_DB=shawk \
  -p 5432:5432 timescale/timescaledb:latest-pg16
```

### 2. Server

```bash
export DATABASE_URL="postgres://shawk:shawk@localhost:5432/shawk"
export ADMIN_TOKEN="$(openssl rand -hex 32)"  # at least 16 characters
export DASHBOARD_GROUP="syshawk"        # host group allowed to log in
export BIND_ADDR="0.0.0.0:8080"
export DASHBOARD_ORIGIN="http://localhost:3000"  # required
cargo run -p shawk-server
```

Migrations (hypertable + 30-day retention policy) run automatically.
Note: needs shadow-read access for login to work - see above.

### 3. Register a probe

In the dashboard, click **+ Add server**, give it a name and copy the install
command (step 4). Anyone who can sign in can do this. Or use the API:

```bash
curl -X POST https://your-shawk-server/api/probes \
  -H "X-Admin-Token: $ADMIN_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"name": "tellus"}'
```

Save the returned `token` - it's shown once and isn't retrievable again.

### 4. Install the probe on the server you want to monitor

On the machine you want monitored (copy or `git clone` this repo onto it
first), run:

```bash
sudo ./deploy/install-probe.sh https://your-shawk-server/api/ingest <token-from-step-3>
```

This builds `shawk-probe` from source (installing Rust via rustup first
if it's not already present), creates a dedicated `shawk` system user,
installs the binary to `/opt/shawk`, and enables + starts it
as a systemd service, so it also starts at boot. To upgrade later, pull and
run `sudo ./deploy/install-probe.sh` without arguments.

The probe is configured with two environment variables, which the
installer writes to `/etc/shawk/probe.env` (readable by root only):

```
SHAWK_WEBHOOK_URL="https://your-shawk-server/api/ingest"
SHAWK_WEBHOOK_KEY="<token-from-step-3>"
```

After editing the file, run `systemctl restart shawk-probe`. Probes
installed earlier keep using `server_url` and `token` from `probe.toml`.

```bash
systemctl status shawk-probe    # check it's running
journalctl -u shawk-probe -f    # watch its logs
```

Repeat on every server you want to monitor - each one needs its own
probe registered (step 3) with its own token.

For local dev/testing without installing anything system-wide, you can
also just run it directly:

```bash
cargo run -p shawk-probe -- crates/probe/probe
```

(set `SHAWK_WEBHOOK_URL` and `SHAWK_WEBHOOK_KEY` first)

### 5. Dashboard

```bash
cd dashboard
cp .env.local.example .env.local   # point NEXT_PUBLIC_API_URL at the server
npm install
npm run dev
```

**Important for local dev:** access the dashboard via the same hostname
your `NEXT_PUBLIC_API_URL` uses (e.g. both `localhost`, not one on
`localhost` and one on `127.0.0.1`) — browsers treat those as different
sites, which breaks the session cookie. In a real deployment, put the
dashboard and API behind the same public hostname via your reverse proxy
(e.g. `/` -> dashboard, `/api/*` -> shawk-server) so this isn't a concern
and cookies stay first-party.

Log in with any account on the server's host that's a member of the
`syshawk` group.

## Terminal dashboard

`shawk-tui` shows the probes, usage, network graph and top processes in a
terminal. It logs in with the same account as the web dashboard.

```bash
cargo install --locked --path crates/tui
shawk-tui http://localhost:8088            # on the server itself
shawk-tui https://syshawk.example.com      # through your HTTPS proxy
```

Plain HTTP is refused for other hosts because it would send your password in
clear text. From another machine without HTTPS, use an SSH tunnel:
`ssh -L 8088:localhost:8088 server`, then point it at `http://localhost:8088`.

Keys: up/down or j/k select a probe, g edits the alarms, q quits.

## Mail alarms

The server mails through [lgjt mailer](https://github.com/JohannesThoren/lgjt-mailer)
when a probe goes offline, or CPU, memory or a disk stays over its limit, and
again when it recovers. Create an API key under `/nycklar` in the mailer, set
`ALERT_MAILER_URL`, `ALERT_MAILER_KEY` and `ALERT_TO` in `.env` (see
`.env.example` for the limits), then `docker compose up -d --build`.

Alarms are edited with **Alarms** in the web dashboard or `g` in `shawk-tui`.
CPU, memory, swap, load (per core), download and upload (MB/s), disks and offline each have
a default for all servers, and a server can override any of them. Each disk can
have its own rule, and a server can watch processes by name. Every alarm except
offline and processes has a critical limit and an optional warning limit. Swap,
load, download and upload are off until you switch them on.

Mail and webhook can each be switched off in either dashboard without losing
the settings; their addresses and keys are only set in `.env`.

Recipients can be set for everyone or per server (empty means `ALERT_TO`), and
you choose whether recoveries are mailed and how often an active alarm is
repeated. Anyone who can sign in can change who is mailed. Changes apply at
once. The `ALERT_*` values in `.env` are only used until the first save.

Process watches need a probe built from this version; older probes do not send
the process list, so those watches stay silent.

To try it, stop one probe: the mail should arrive after about two minutes.
Active alarms are kept in memory, so after a server restart a problem that is
still there is mailed again.

### Webhook

Set `ALERT_WEBHOOK_URL` (and optionally `ALERT_WEBHOOK_TOKEN`) to send the same
alarms to another system, with or without mail:

```json
{"source": "syshawk", "events": [{
  "server_id": "…", "server": "tellus", "alarm": "disk:/", "status": "critical",
  "value": 93.2, "limit": 90.0, "reminder": false,
  "time": "2026-12-27T16:00:00Z", "message": "LARM tellus: disk / 93% (gräns 90%)"}]}
```

`status` is `critical`, `warning` or `ok`; match on `server_id` + `alarm` to
close an alarm. Recoveries are always posted. A failed post is retried (the last
200 events are kept). If something recovers while the server is down, no `ok`
is sent for it.

## History

The dashboards show live data, and 24 h, 7 d or 30 d (`t` in `shawk-tui`) showing
the peaks. The server summarises snapshots into 5 minute blocks once a
minute; both are kept for 30 days.

## Not yet built

- Admin UI for registering probes (it's a raw curl call right now).
