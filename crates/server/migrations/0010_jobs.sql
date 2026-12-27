-- Checks of kind "job" wait to be pinged instead of calling out.
ALTER TABLE checks
    ADD COLUMN IF NOT EXISTS token      TEXT,
    ADD COLUMN IF NOT EXISTS last_ping  TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS created_at TIMESTAMPTZ NOT NULL DEFAULT now();
CREATE UNIQUE INDEX IF NOT EXISTS checks_token ON checks (token);
