#!/usr/bin/env bash
# Syncs a syshawk2.tar.gz update into your existing repo clone, then
# commits and pushes it. Run this from inside (or pass the path to)
# your existing syshawk2 checkout.
#
# Usage:
#   ./deploy/apply-update.sh [path-to-tar.gz] [path-to-repo]
#
# Both arguments are optional:
#   path-to-tar.gz  defaults to the most recently modified
#                   syshawk2*.tar.gz in ~/Downloads
#   path-to-repo    defaults to the current directory

set -euo pipefail

find_latest_tarball() {
  ls -t "$HOME/Downloads"/syshawk2*.tar.gz 2>/dev/null | head -n1
}

TARBALL="${1:-$(find_latest_tarball)}"
REPO_DIR="${2:-$(pwd)}"

if [ -z "$TARBALL" ] || [ ! -f "$TARBALL" ]; then
  echo "Couldn't find a syshawk2*.tar.gz automatically." >&2
  echo "Usage: $0 <path-to-tar.gz> [path-to-repo]" >&2
  exit 1
fi

if [ ! -f "$REPO_DIR/Cargo.toml" ]; then
  echo "'$REPO_DIR' doesn't look like the syshawk2 repo (no Cargo.toml)." >&2
  echo "Usage: $0 [path-to-tar.gz] <path-to-repo>" >&2
  exit 1
fi

echo "==> Using tarball: $TARBALL"
echo "==> Syncing into:  $REPO_DIR"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
tar xzf "$TARBALL" -C "$TMP_DIR"

# Sync everything except .git (keep your real history/remote) and any
# local secrets/config that shouldn't be overwritten by a code update.
rsync -a --delete \
  --exclude='.git' \
  --exclude='.env' \
  --exclude='.env.local' \
  --exclude='node_modules' \
  --exclude='target' \
  --exclude='.next' \
  "$TMP_DIR/syshawk2/" "$REPO_DIR/"

cd "$REPO_DIR"
if [ -z "$(git status --porcelain)" ]; then
  echo "==> No changes - already up to date."
  exit 0
fi

git add -A
git commit -m "Sync update $(date -u +%Y-%m-%dT%H:%M:%SZ)"
git push

echo
echo "Done. Now, on whatever machine actually runs the stack:"
echo "  git pull"
echo "  docker compose up -d --build"
