-- The business's account at Meta, which all its numbers share.
SET LOCAL ROLE org;

CREATE TABLE whatsapp.accounts (
    -- Meta's own id of the account, and of the business it belongs to.
    id            text PRIMARY KEY CHECK (id <> ''),
    business_id   text,
    business      text NOT NULL DEFAULT '',
    connected_at  timestamptz NOT NULL DEFAULT now(),
    verified_at   timestamptz,
    currency      text,
    country       text,
    -- While Meta holds back only templates, or everything, and why. A locked account stays
    -- so until a review.
    templates_stopped_until timestamptz,
    templates_stopped_why   text,
    stopped_until timestamptz,
    stopped_why   text,
    locked_at     timestamptz,
    -- How many templates it can have, and how far Blank's own copy of them is.
    templates_most integer,
    templates_copied_at timestamptz,
    templates_copying   integer,
    -- How it pays Meta: 'card', 'money added' or 'credit'. The money left is in the
    -- smallest unit of its currency.
    pays_by       text,
    money_left    bigint,
    money_at      timestamptz,
    offer_terms_at timestamptz,
    -- Settings as Meta has them: offers, the catalog with its list and columns, and the
    -- details a business that sells has to show.
    offers        jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(offers) = 'object'),
    catalog       jsonb CHECK (jsonb_typeof(catalog) = 'object'),
    details       jsonb CHECK (jsonb_typeof(details) = 'object')
);
COMMENT ON TABLE whatsapp.accounts IS 'The account at Meta that the numbers share.';

-- What belongs to no single number is seen by whoever sees at least one.
ALTER TABLE whatsapp.accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_any_number ON whatsapp.accounts
    USING (EXISTS (SELECT 1 FROM whatsapp.numbers));
CREATE POLICY blank ON whatsapp.accounts TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.accounts TO blank_core;

RESET ROLE;
