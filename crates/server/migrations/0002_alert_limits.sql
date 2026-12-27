-- One row: the limits set from a dashboard. No row means the .env defaults.
CREATE TABLE IF NOT EXISTS alert_limits (
    only_row      BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (only_row),
    cpu_pct       DOUBLE PRECISION NOT NULL,
    mem_pct       DOUBLE PRECISION NOT NULL,
    disk_pct      DOUBLE PRECISION NOT NULL,
    after_secs    BIGINT NOT NULL,
    offline_secs  BIGINT NOT NULL
);
