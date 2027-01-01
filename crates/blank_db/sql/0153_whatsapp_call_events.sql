-- What Meta tells about calls is worked off beside the rest, so that a call rings at once also
-- while many messages or old chats wait.
ALTER TABLE blank_core.whatsapp_events
    ADD COLUMN calls boolean NOT NULL GENERATED ALWAYS AS
        (coalesce(body #>> '{entry,0,changes,0,field}', '') = 'calls') STORED;
DROP INDEX blank_core.whatsapp_events_due;
CREATE INDEX whatsapp_events_due ON blank_core.whatsapp_events (calls, next_try_at, place);
