-- What the alarms have said. No foreign key: history outlives a removed server.
CREATE TABLE IF NOT EXISTS alarm_events (
    id        BIGSERIAL PRIMARY KEY,
    time      TIMESTAMPTZ NOT NULL,
    probe_id  UUID NOT NULL,
    server    TEXT NOT NULL,
    alarm     TEXT NOT NULL,
    status    TEXT NOT NULL,
    message   TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS alarm_events_time ON alarm_events (time DESC);
