# Hardening syshawk2

## Goal
Syshawk must be safe to reach through the reverse proxy. Probe, server and dashboard stay.

## Not for now
Alarms, own dashboard accounts, monitoring of the server itself and backup.

## Options
- **Harden version two (chosen):** least work, the setup already works.
- **Rewrite as version three:** cleaner start, but everything has to be built again.
- **Keep the terminal behind a lock:** convenient, but a hijacked dashboard can still give a shell. Rejected.

## Changes
1. **Remove the terminal:** the control channel and PTY in the probe, the terminal routes in the server, the terminal component and xterm in the dashboard, dependencies, the `shell` setting and the README text. No token is then sent in any URL.
2. **Origin:** new setting `DASHBOARD_ORIGIN`. CORS and `/api/ws` only let that one in. The server does not start without it.
3. **Login:** at most 5 failed attempts per username and per IP in 15 minutes, then 429. The client IP is read from the proxy, not from a header the client can set itself. Failed attempts are logged without the password.
4. **Cookie:** set `Secure`. Login then requires HTTPS (localhost is exempt in most browsers).
5. **Ports:** the bind address for 8088 and 3030 becomes a setting with `127.0.0.1` as default. Check at deployment that the proxy and the probes still get through.
6. **Tests and CI:** tests for items 2-4, and build plus tests in GitHub Actions.

## Upgrading
Update the server and dashboard first. Metrics from old probes work as before. Then update the probes so the terminal code disappears from the machines. If the `shawk` user was given sudo rights for the terminal, remove them.

## Later
The server still reads the host's `/etc/shadow`. Own accounts would be the next step.
