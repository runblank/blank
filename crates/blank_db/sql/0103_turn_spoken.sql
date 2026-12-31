-- Whether the person spoke the request rather than typed it.
ALTER TABLE blank_core.turns
    ADD COLUMN spoken boolean NOT NULL DEFAULT false;
