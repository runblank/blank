-- One template to many people.
SET LOCAL ROLE org;

CREATE TABLE whatsapp.campaigns (
    name       text PRIMARY KEY CHECK (name <> ''),
    state      text NOT NULL DEFAULT 'draft' CHECK (state IN
               ('draft', 'scheduled', 'sending', 'held', 'paused', 'stopped', 'finished')),
    template   text,
    number     text NOT NULL REFERENCES whatsapp.numbers (name) ON UPDATE CASCADE,
    -- The owner's own list the people come from, and what narrows it.
    list       text,
    filters    jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(filters) = 'object'),
    -- How many people are in it, how many are left out, and how far it got with them.
    people     integer NOT NULL DEFAULT 0,
    left_out   integer NOT NULL DEFAULT 0,
    sent       integer NOT NULL DEFAULT 0,
    delivered  integer NOT NULL DEFAULT 0,
    read       integer NOT NULL DEFAULT 0,
    replied    integer NOT NULL DEFAULT 0,
    failed     integer NOT NULL DEFAULT 0,
    goes_out_at timestamptz,
    cost       numeric(14, 4) NOT NULL DEFAULT 0,
    why        text,

    meta_id    text UNIQUE,
    language   text,
    currency   text,
    -- Where the value of each variable comes from: {"1": {"column": "first_name"}}.
    values     jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(values) = 'object'),
    -- People ticked or unticked by hand: {"only": [...]} or {"leave_out": [...]}.
    by_hand    jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(by_hand) = 'object'),
    -- When Meta chooses who gets it: what it looks for, the budget and its end.
    meta_chooses jsonb CHECK (jsonb_typeof(meta_chooses) = 'object'),
    tapped     integer NOT NULL DEFAULT 0,
    made_by    text,
    edited_at  timestamptz NOT NULL DEFAULT now(),
    state_at   timestamptz NOT NULL DEFAULT now(),
    started_at timestamptz,
    ended_at   timestamptz,
    UNIQUE (name, number)
);
COMMENT ON TABLE whatsapp.campaigns IS 'Every campaign.';

-- The list of campaigns: drafts first, then the newest day.
CREATE INDEX campaigns_newest ON whatsapp.campaigns (goes_out_at DESC NULLS FIRST, name);
CREATE INDEX campaigns_due ON whatsapp.campaigns (goes_out_at) WHERE state = 'scheduled';

ALTER TABLE whatsapp.messages ADD FOREIGN KEY (campaign)
    REFERENCES whatsapp.campaigns (name) ON UPDATE CASCADE ON DELETE SET NULL;

ALTER TABLE whatsapp.campaigns ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_their_numbers ON whatsapp.campaigns
    USING (number IN (SELECT n.name FROM whatsapp.numbers n));
CREATE POLICY blank ON whatsapp.campaigns TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.campaigns TO blank_core;

RESET ROLE;
