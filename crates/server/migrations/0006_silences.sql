-- Alarms switched off for a while, for maintenance.
CREATE TABLE IF NOT EXISTS silences (
    probe_id  UUID PRIMARY KEY REFERENCES probes(id) ON DELETE CASCADE,
    until     TIMESTAMPTZ NOT NULL
);
