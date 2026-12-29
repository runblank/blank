-- Example rows kept with a waiting structure change for the setup preview, as a JSON list.
-- Empty when the row carries none.
ALTER TABLE blank_core.proposals
    ADD COLUMN examples jsonb NOT NULL DEFAULT '[]'::jsonb
        CHECK (jsonb_typeof(examples) = 'array');
