#!/bin/sh
# Replaces the database with a dump. Stop the server first.
#   docker compose stop server
#   docker compose run --rm --entrypoint sh backup /restore-db.sh /backups/<file>.dump
#   docker compose start server
set -eu
file=${1:?usage: restore-db.sh <file.dump>}
db=${PGDATABASE:-shawk}
# Fails here, before anything is dropped, if the file is not a readable dump.
pg_restore --list "$file" >/dev/null
# And here if the new database could not be created after the old one is gone.
can=$(psql -d postgres -tAc "SELECT rolsuper OR rolcreatedb FROM pg_roles WHERE rolname = current_user")
[ "$can" = t ] || { echo "this user may not create databases, nothing was changed" >&2; exit 1; }

psql -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS \"$db\" WITH (FORCE)" -c "CREATE DATABASE \"$db\""
timescale=$(psql -d "$db" -tAc "SELECT 1 FROM pg_available_extensions WHERE name = 'timescaledb'")
if [ "$timescale" = 1 ]; then
    psql -d "$db" -v ON_ERROR_STOP=1 -c "CREATE EXTENSION IF NOT EXISTS timescaledb" -c "SELECT timescaledb_pre_restore()"
fi
status=0
pg_restore -d "$db" --no-owner "$file" || status=$?
if [ "$timescale" = 1 ]; then
    psql -d "$db" -v ON_ERROR_STOP=1 -c "SELECT timescaledb_post_restore()"
fi
psql -d "$db" -qc "ANALYZE"
if [ "$status" != 0 ]; then
    echo "pg_restore reported errors, check the output above before starting the server" >&2
    exit "$status"
fi
echo "restored $db from $file"
