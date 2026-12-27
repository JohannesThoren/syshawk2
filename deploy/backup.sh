#!/bin/sh
# Dumps the database now and then every night. Runs in the backup container.
set -eu
DIR=${BACKUP_DIR:-/backups}
HOUR=${BACKUP_HOUR_UTC:-2}
KEEP=${BACKUP_KEEP_DAYS:-14}
# The dumps hold password hashes.
umask 077

dump() {
    file="$DIR/shawk-$(date -u +%Y%m%d-%H%M%S).dump"
    # Written under another name, so a half finished dump never looks complete.
    if pg_dump -Fc -f "$file.tmp"; then
        mv "$file.tmp" "$file"
        echo "backup written: $file"
        # Only after a good dump, so failures never eat the old ones.
        find "$DIR" -name 'shawk-*.dump' -mtime +"$KEEP" -delete
        # Tells a shawk job check that the night's backup happened.
        if [ -n "${BACKUP_PING_URL:-}" ]; then
            wget -q -T 10 -O /dev/null "$BACKUP_PING_URL" || echo "could not ping" >&2
        fi
    else
        rm -f "$file.tmp"
        echo "backup FAILED" >&2
        return 1
    fi
}

if [ "${1:-}" = once ]; then
    dump
    exit
fi

while true; do
    dump || true
    wait=$(( (HOUR * 3600 - $(date +%s) % 86400 + 86400) % 86400 ))
    [ "$wait" -gt 0 ] || wait=86400
    sleep "$wait"
done
