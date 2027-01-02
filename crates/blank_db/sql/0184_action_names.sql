-- What the Scheduled page searches: the name of a row in small letters, kept with the order in
-- which the page shows what is over, so that many thousands of them are looked through at once.
ALTER TABLE blank_core.proposals
    ADD COLUMN find text GENERATED ALWAYS AS (lower(left(card->>'name', 300))) STORED;

DROP INDEX blank_core.proposals_over;
CREATE INDEX proposals_over ON blank_core.proposals (person, decided_at DESC, id DESC)
    INCLUDE (find)
    WHERE run_at IS NOT NULL AND status IN ('approved', 'failed');
