# Shawk 2.0

A spiritual successor to [syshawk](https://github.com/JohannesThoren/syshawk):
a probe + server + dashboard for monitoring your own servers, with a
its own dashboard accounts.

## Components

- `crates/common` — shared Rust types for probe<->server communication.
- `crates/probe` — collects host metrics (CPU, RAM, disk, network, top
  processes) and pushes them to the server over HTTPS. Runs as a systemd
  service on each monitored machine.
- `crates/server` — receives snapshots, stores them in Postgres/TimescaleDB,
  detects when a probe goes silent, signs dashboard users in against its own
  accounts, and serves a REST + WebSocket API.
- `dashboard/` — Next.js dashboard: login screen, live server list,
  per-server metrics with sparkline history and a top-processes table.

## Why push, not poll

Probes push snapshots to the server rather than the server polling them.
Monitored machines only need outbound HTTPS - no inbound ports to open.
A missed heartbeat (no snapshot for 30s) marks a probe offline.

## Dashboard accounts

The dashboard has its own accounts, stored in the database with argon2 password
hashes. Nobody can sign in until you create one. With Docker Compose:

```bash
docker compose exec server /app/shawk-server adduser yourname
```

Without Docker, set `DATABASE_URL` and run `shawk-server adduser yourname`.
The command asks for the password (at least 10 characters). Run it again for
the same name to change the password.

```bash
shawk-server users             # list accounts
shawk-server deluser yourname  # remove one
```

Removing an account or changing its password ends its sessions. Sessions are
in-memory and cookie-based (12h expiry); restarting `shawk-server` logs
everyone out.

**Upgrading from a version that used the server's Linux accounts:** create an
account as above. `DASHBOARD_GROUP` in `.env` is no longer used, and the server
no longer reads `/etc/shadow`.

## Day to day

- **Log**: the alarm history, kept for 90 days (`l` in the terminal dashboard).
  Active alarms are reported, and logged, again after a server restart.
- **Silence**: switches one server's alarms off for 1, 4 or 24 hours. What is
  still wrong afterwards alarms then (`s` in the terminal dashboard, one hour).
- **Rename** and **Remove**: on the server's page. Removing deletes its
  measurements and stops its key from working.

## Services and containers

Watch a systemd service or a container the same way as a process: in the alarm
settings for one server, add `service:nginx` or `docker:web`. The probe lists
services without extra rights. To list containers, the `shawk` user needs access
to Docker:

```bash
sudo usermod -aG docker shawk && sudo systemctl restart shawk-probe
```

Access to Docker is as powerful as root on that host, so add it only where you
want container alarms.

## Scheduled jobs

Add a check of type **job** with how often it should report, such as `25h`
(`m`, `h` or `d`). It gets a secret ping address; call it when the job is done:

```sh
./backup.sh && curl -fsS https://monitor.example/api/ping/<token>
```

If no ping arrives within the period, you get an alarm. For the built-in backup,
put `http://server:8080/api/ping/<token>` in `BACKUP_PING_URL`.

## Disk forecast

**Disk full within** (default 7 days) warns when a disk, at the rate it grew
over the last 24 hours, will be full that soon. It needs six hours of history.

## Acknowledging

Open alarms are listed at the top of **Log** (`l` in the terminal dashboard,
then `a`). Acknowledging stops the reminders until the alarm clears or changes.
Open alarms are saved, so this survives a restart.

Every alarm has a `ref` (`SH-3f9a2c1b`) in the webhook, the same from open to
cleared, so the receiver can match the two.

## Maintenance windows

Weekly times when nothing is judged or said, for one server or for everything
(checks included). Set them in the web dashboard under **Alarms**, or in the
terminal dashboard with `g`, then `w` (`sun 03:00 60`, `mon-fri 22:00 120`;
`r` removes the selected one). Times are in `TIMEZONE`, which the compose file
sets to `Europe/Stockholm`. This is separate from the one-off silence button.

## Testing the channels

**Send test** under **Alarms** (`s` in the terminal dashboard) sends a test
message by mail and webhook and shows what each one answered. The webhook gets
`"status": "ok"` and `"alarm": "test"`.

## Backups

The `backup` service writes a dump to `./backups` when it starts and then every
night (`BACKUP_HOUR_UTC`), and keeps them `BACKUP_KEEP_DAYS` days. Take one by
hand with `docker compose exec backup sh /backup.sh once`.

To restore:

```sh
docker compose stop server
docker compose run --rm --entrypoint sh backup /restore-db.sh /backups/<file>.dump
docker compose start server
```

The files are on the same disk as the database: copy them to another machine as
well. They hold password hashes and probe token hashes.

## Message texts

All alarm messages can be reworded: in the web dashboard under **Alarms** → all
servers → **message texts**, or in the terminal dashboard (`g`, scroll to the
bottom, `e` edits, `r` restores). The texts apply to mail, the webhook's
`message` field and the alarm history. Entries already in the history keep the
wording they were sent with. Placeholders such as `{server}` and `{value}` are
filled in; an unknown one is left as written.

## Checks

Under **Checks** in the web dashboard, the server itself watches addresses once
a minute: an HTTP(S) address (below status 400 is up, redirects are not
followed) or a `host:port`. Two failures in a row alarm. For HTTPS it also warns
when the certificate has under 14 days left, critically at 3. Checks run from
where `shawk-server` runs, so `localhost` means the server (or its container).

## Watching the watcher

A dead server sends no alarms. Set `HEARTBEAT_URL` to an address at a service
that expects a regular ping (Healthchecks.io or Uptime Kuma's push monitor, for
example). The server calls it once a minute while it can reach its database, and
the other service warns you when the calls stop. Run that service on another
machine.

## Running it with Docker Compose

This is the easiest way to run the server + dashboard together, and is
close to how this is meant to be deployed on a real box.

```bash
cp .env.example .env
# edit .env: set POSTGRES_PASSWORD, ADMIN_TOKEN (openssl rand -hex 32), DASHBOARD_ORIGIN,
# and PUBLIC_API_URL (see the comments in .env.example -
# PUBLIC_API_URL must be reachable from the *browser*, not just the
# compose network)

docker compose up -d --build
```

This starts three containers: `db` (Postgres + TimescaleDB, migrations
run automatically), `server`, and `dashboard`. The dashboard is on
`:3030`, the API on `:8088` (both bound to `127.0.0.1` by default - put
your reverse proxy in front for real access).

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
export BIND_ADDR="0.0.0.0:8080"
export DASHBOARD_ORIGIN="http://localhost:3000"  # required
cargo run -p shawk-server
```

Migrations (hypertable + 30-day retention policy) run automatically.
Create your account with `cargo run -p shawk-server -- adduser yourname`.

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

Log in with a dashboard account (see "Dashboard accounts").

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
  "time": "2026-12-27T16:00:00Z", "message": "ALARM tellus: disk / 93% (limit 90%)"}]}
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
