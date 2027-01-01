-- The catalog as Meta has it. The products themselves are one of the owner's own lists.
SET LOCAL ROLE org;

CREATE TABLE whatsapp.products (
    code       text PRIMARY KEY CHECK (code <> ''),
    name       text NOT NULL DEFAULT '',
    -- In the smallest unit of the currency, such as paise or cents.
    price      bigint CHECK (price >= 0),
    -- How many there are. Empty when the list doesn't say.
    in_stock   integer,
    state      text NOT NULL DEFAULT 'not sent' CHECK (state IN
               ('shown', 'in review', 'rejected', 'not sent')),
    why        text,

    currency   text,
    about      text NOT NULL DEFAULT '',
    -- Where its picture lies in the files folder.
    picture    text,
    meta_id    text,
    -- The key of its row in the owner's list.
    row        jsonb,
    state_at   timestamptz NOT NULL DEFAULT now(),
    changed_at timestamptz NOT NULL DEFAULT now()
);
COMMENT ON TABLE whatsapp.products IS 'The catalog as Meta has it.';
CREATE INDEX products_name ON whatsapp.products (name, code);
CREATE INDEX products_state ON whatsapp.products (state, name, code);

ALTER TABLE whatsapp.products ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_any_number ON whatsapp.products
    USING (EXISTS (SELECT 1 FROM whatsapp.numbers));
CREATE POLICY blank ON whatsapp.products TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.products TO blank_core;

RESET ROLE;
