#!/usr/bin/env bash
# Builds shawk-probe and installs it as a systemd service, in one step.
#
# First install:  sudo ./deploy/install-probe.sh <server_url> <token> [interval_secs]
# Upgrade:        sudo ./deploy/install-probe.sh      (keeps the existing config)
#
#   server_url     Base URL of shawk-server, e.g. https://syshawk.lgjt.xyz
#   token          Token returned when you registered this probe
#                  (POST /api/probes with X-Admin-Token)
#   interval_secs  Optional, defaults to 5
#
# Run this from inside a clone/copy of the syshawk2 repo.

set -euo pipefail

USAGE="Usage: $0 [<server_url> <token> [interval_secs]]"
SERVER_URL="${1:-}"
TOKEN="${2:-}"
INTERVAL="${3:-5}"
INSTALL_DIR=/opt/shawk
CONFIG="$INSTALL_DIR/probe.toml"

if [ "$(id -u)" -ne 0 ]; then
  echo "Run this as root (sudo)." >&2
  exit 1
fi

# Both or neither; neither only makes sense when there is a config to keep.
if { [ -n "$SERVER_URL" ] && [ -z "$TOKEN" ]; } || { [ -z "$SERVER_URL" ] && [ ! -f "$CONFIG" ]; }; then
  echo "$USAGE" >&2
  exit 1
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

if [ -n "$SERVER_URL" ]; then
  case "$SERVER_URL" in
    https://*|http://localhost*|http://127.0.0.1*) ;;
    *) echo "WARNING: $SERVER_URL is not HTTPS - the probe token is sent in clear text." >&2 ;;
  esac

  # The file holds the token: never let it exist world-readable.
  (
    umask 077
    cat > "$CONFIG" <<CONF
server_url = "$SERVER_URL"
token = "$TOKEN"
interval_secs = $INTERVAL
top_processes = 15
CONF
  )
else
  echo "==> Keeping the existing $CONFIG"
  SERVER_URL="the server in $CONFIG"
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
echo "Done. shawk-probe is running and reporting to $SERVER_URL"
echo "  status: systemctl status shawk-probe"
echo "  logs:   journalctl -u shawk-probe -f"
