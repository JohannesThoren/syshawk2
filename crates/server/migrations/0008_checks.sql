-- Addresses the server itself keeps an eye on.
CREATE TABLE IF NOT EXISTS checks (
    id      UUID PRIMARY KEY,
    name    TEXT NOT NULL,
    kind    TEXT NOT NULL,
    target  TEXT NOT NULL
);
