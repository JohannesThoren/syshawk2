-- Five minute highs and lows, so that long trends don't scan every raw snapshot.
CREATE TABLE IF NOT EXISTS rollups (
    probe_id  UUID NOT NULL REFERENCES probes(id) ON DELETE CASCADE,
    time      TIMESTAMPTZ NOT NULL,
    cpu       DOUBLE PRECISION,
    mem       DOUBLE PRECISION,
    disk      DOUBLE PRECISION,
    -- Bytes per second.
    rx        DOUBLE PRECISION,
    tx        DOUBLE PRECISION,
    cpu_low   DOUBLE PRECISION,
    mem_low   DOUBLE PRECISION,
    disk_low  DOUBLE PRECISION,
    rx_low    DOUBLE PRECISION,
    tx_low    DOUBLE PRECISION,
    PRIMARY KEY (probe_id, time)
);
