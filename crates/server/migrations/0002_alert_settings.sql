-- One row: the alarm settings saved from a dashboard. No row means the .env defaults.
CREATE TABLE IF NOT EXISTS alert_settings (
    only_row  BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (only_row),
    data      JSONB NOT NULL
);
