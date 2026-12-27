-- Dashboard accounts. Managed with `shawk-server adduser` / `deluser`.
CREATE TABLE IF NOT EXISTS users (
    username      TEXT PRIMARY KEY,
    -- Argon2 in PHC string format, salt and parameters included.
    password_hash TEXT NOT NULL
);
