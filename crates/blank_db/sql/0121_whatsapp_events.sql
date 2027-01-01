-- Each event from Meta as it came, saved before it is answered and taken out once it is
-- worked off. Only Blank's own role reaches it.
CREATE TABLE blank_core.whatsapp_events (
    place       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    came_at     timestamptz NOT NULL DEFAULT now(),
    body        jsonb NOT NULL,
    -- How often it was tried, and when next. An event that can't be worked off stays.
    tries       integer NOT NULL DEFAULT 0,
    next_try_at timestamptz NOT NULL DEFAULT now(),
    error       text
);
CREATE INDEX whatsapp_events_due ON blank_core.whatsapp_events (next_try_at, place);

REVOKE ALL ON TABLE blank_core.whatsapp_events FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_events FROM org;
