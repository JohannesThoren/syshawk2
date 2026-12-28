-- What is wrong right now, so refs and acknowledgements survive a restart.
CREATE TABLE open_alarms (
    server_id UUID NOT NULL,
    alarm TEXT NOT NULL,
    server TEXT NOT NULL,
    status TEXT NOT NULL,
    message TEXT NOT NULL,
    since TIMESTAMPTZ NOT NULL,
    ref TEXT NOT NULL,
    acked_by TEXT,
    PRIMARY KEY (server_id, alarm)
);
