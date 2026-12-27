#!/usr/bin/env bash
# Builds shawk-probe and installs it as a systemd service, in one step.
#
# First install:  sudo ./deploy/install-probe.sh <webhook_url> <key> [interval_secs]
#            or:  sudo SHAWK_WEBHOOK_URL=... SHAWK_WEBHOOK_KEY=... ./deploy/install-probe.sh
# Upgrade:        sudo ./deploy/install-probe.sh      (keeps the existing settings)
#
#   webhook_url    Where the probe sends, e.g.
#                  https://syshawk.lgjt.xyz/api/ingest
#                  (a bare server address gets /api/ingest added)
#   key            Token returned when you registered this probe
#                  (POST /api/probes with X-Admin-Token)
#   interval_secs  Optional, defaults to 5
#
# Run this from inside a clone/copy of the syshawk2 repo.

set -euo pipefail

USAGE="Usage: $0 [<webhook_url> <key> [interval_secs]]"
URL="${1:-${SHAWK_WEBHOOK_URL:-}}"
KEY="${2:-${SHAWK_WEBHOOK_KEY:-}}"
INTERVAL="${3:-5}"
INSTALL_DIR=/opt/shawk
CONFIG="$INSTALL_DIR/probe.toml"
ENV_FILE=/etc/shawk/probe.env

if [ "$(id -u)" -ne 0 ]; then
  echo "Run this as root (sudo)." >&2
  exit 1
fi

# Both or neither; neither only makes sense when there are settings to keep.
if { [ -n "$URL" ] && [ -z "$KEY" ]; } || { [ -z "$URL" ] && [ -n "$KEY" ]; } ||
   { [ -z "$URL" ] && [ ! -f "$ENV_FILE" ] && [ ! -f "$CONFIG" ]; }; then
  echo "$USAGE" >&2
  exit 1
fi

if [ -n "$URL" ]; then
  URL="${URL%/}"
  case "${URL#*://}" in
    */*) ;;
    *) URL="$URL/api/ingest" ;;
  esac
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$SCRIPT_DIR"

if [ ! -f Cargo.toml ]; then
  echo "Couldn't find the syshawk2 repo root (no Cargo.toml next to deploy/). Run this from inside the repo." >&2
  exit 1
fi

# Build as the user who ran sudo: that is where Rust lives, and it keeps
# target/ from ending up owned by root.
BUILD_USER="${SUDO_USER:-root}"
BUILD_HOME="$(getent passwd "$BUILD_USER" | cut -d: -f6)"
as_builder() {
  if [ "$BUILD_USER" = root ]; then
    env PATH="$BUILD_HOME/.cargo/bin:$PATH" "$@"
  else
    sudo -u "$BUILD_USER" -H env PATH="$BUILD_HOME/.cargo/bin:$PATH" "$@"
  fi
}

if ! as_builder sh -c 'command -v cargo' >/dev/null 2>&1; then
  echo "==> Rust not found, installing via rustup for $BUILD_USER..."
  as_builder sh -c "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable"
fi

echo "==> Building shawk-probe (release)..."
as_builder cargo build --release --locked -p shawk-probe

echo "==> Creating 'shawk' system user..."
if ! id -u shawk >/dev/null 2>&1; then
  useradd --system --no-create-home --shell /usr/sbin/nologin shawk
fi

echo "==> Installing to $INSTALL_DIR..."
mkdir -p "$INSTALL_DIR"
# install replaces the file, so this also works while the probe is running.
install -m 755 target/release/shawk-probe "$INSTALL_DIR/shawk-probe"

if [ -n "$URL" ]; then
  case "$URL" in
    https://*|http://localhost*|http://127.0.0.1*) ;;
    *) echo "WARNING: $URL is not HTTPS - the key is sent in clear text." >&2 ;;
  esac

  # systemd reads this as root, so the probe's own user needs no access. The
  # file holds the key: never let it exist world-readable.
  install -d -m 755 /etc/shawk
  (
    umask 077
    printf 'SHAWK_WEBHOOK_URL="%s"\nSHAWK_WEBHOOK_KEY="%s"\n' "$URL" "$KEY" > "$ENV_FILE"
  )
  # Rewritten so an old token does not stay behind in it.
  printf 'interval_secs = %s\ntop_processes = 15\n' "$INTERVAL" > "$CONFIG"
else
  echo "==> Keeping the existing settings"
  URL="the address it had before"
fi

chown -R shawk:shawk "$INSTALL_DIR"
chmod 700 "$INSTALL_DIR"
chmod 600 "$CONFIG"

echo "==> Installing systemd service..."
install -m 644 deploy/shawk-probe.service /etc/systemd/system/shawk-probe.service
systemctl daemon-reload
systemctl enable shawk-probe
systemctl restart shawk-probe

echo
echo "Done. shawk-probe is running and reporting to $URL"
echo "  status: systemctl status shawk-probe"
echo "  logs:   journalctl -u shawk-probe -f"
