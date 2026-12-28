-- What the webhook has not taken yet, so a restart does not lose it.
CREATE TABLE webhook_queue (id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id), events JSONB NOT NULL);
