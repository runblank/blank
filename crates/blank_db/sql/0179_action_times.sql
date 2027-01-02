-- A row on Today can have a time. Once a person says yes it is `scheduled`: it waits for its
-- time and then runs by itself. The key in `token` is there while it runs, so that it never
-- runs twice. The times of such a row are whole seconds.
ALTER TABLE blank_core.proposals
    DROP CONSTRAINT proposals_status_check;
ALTER TABLE blank_core.proposals
    ADD CONSTRAINT proposals_status_check
        CHECK (status IN ('waiting', 'held', 'scheduled', 'approved', 'failed', 'withdrawn')),
    -- When it should run. Nothing: as soon as a person says yes.
    ADD COLUMN run_at     timestamptz,
    -- When a person said yes to it, and when it last began.
    ADD COLUMN agreed_at  timestamptz,
    ADD COLUMN started_at timestamptz,
    -- The request it was prepared in. A copy for somebody else has the row without the request.
    ADD COLUMN turn_id    bigint,
    -- How far it is while it runs: {"done": 3, "of": 12, "what": "steps"}.
    ADD COLUMN progress   jsonb CHECK (jsonb_typeof(progress) = 'object'),
    -- Whether trying again can help, when it couldn't be done.
    ADD COLUMN again      boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT proposals_scheduled_at CHECK (status <> 'scheduled' OR run_at IS NOT NULL);

-- The next one to run, for everybody.
CREATE INDEX proposals_due ON blank_core.proposals (run_at, id)
    WHERE status = 'scheduled' AND token IS NULL;

-- What one person has: running, waiting for its time, and over.
CREATE INDEX proposals_running ON blank_core.proposals (person, started_at, id)
    WHERE status = 'scheduled' AND token IS NOT NULL;
CREATE INDEX proposals_scheduled ON blank_core.proposals (person, run_at, id)
    WHERE status = 'scheduled' AND token IS NULL;
CREATE INDEX proposals_over ON blank_core.proposals (person, decided_at DESC, id DESC)
    WHERE run_at IS NOT NULL AND status IN ('approved', 'failed');

-- What Today shows: everything open, what couldn't be done at its time, and the rows decided
-- lately.
CREATE INDEX proposals_open ON blank_core.proposals (person, id)
    WHERE status IN ('waiting', 'held') OR (status = 'failed' AND run_at IS NOT NULL);
CREATE INDEX proposals_decided ON blank_core.proposals (person, decided_at)
    WHERE status IN ('approved', 'failed');
