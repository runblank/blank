-- News from Meta that can't be kept is tried a few times and then set aside, so that it holds
-- nothing else up. It is tried again when the server starts.
ALTER TABLE blank_core.whatsapp_events
    ADD COLUMN refused integer NOT NULL DEFAULT 0,
    ADD COLUMN aside_at timestamptz;
DROP INDEX blank_core.whatsapp_events_due;
CREATE INDEX whatsapp_events_due ON blank_core.whatsapp_events (calls, next_try_at, place)
    WHERE aside_at IS NULL;
