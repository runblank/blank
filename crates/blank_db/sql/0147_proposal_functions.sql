-- A row on Today can stand for a function of WhatsApp in place of row changes: what it is
-- called and what it is given, what it said it would do, and the function that takes it
-- back, when there is one. Approving the row runs it. The key in `token` is there while it
-- runs, so that it never runs twice.
ALTER TABLE blank_core.proposals
    ADD COLUMN function jsonb CHECK (jsonb_typeof(function) = 'object');
