-- Five minute summaries, so that long trends don't scan every raw snapshot.
CREATE TABLE IF NOT EXISTS rollups (
    probe_id  UUID NOT NULL REFERENCES probes(id) ON DELETE CASCADE,
    time      TIMESTAMPTZ NOT NULL,
    samples   BIGINT NOT NULL,
    cpu       DOUBLE PRECISION,
    cpu_max   DOUBLE PRECISION,
    mem       DOUBLE PRECISION,
    mem_max   DOUBLE PRECISION,
    disk      DOUBLE PRECISION,
    -- Bytes moved during `net_secs`, the time they are known to cover.
    rx_bytes  DOUBLE PRECISION,
    rx_max    DOUBLE PRECISION,
    tx_bytes  DOUBLE PRECISION,
    tx_max    DOUBLE PRECISION,
    net_secs  DOUBLE PRECISION,
    PRIMARY KEY (probe_id, time)
);
