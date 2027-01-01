-- Money asked for in a chat, and where it is paid. Amounts are in the smallest unit of
-- their currency, such as paise or cents. No key of a payment company is ever here.
SET LOCAL ROLE org;

CREATE TABLE whatsapp.payment_accounts (
    name       text PRIMARY KEY CHECK (name <> ''),
    -- The company it goes through, or a UPI ID with its address.
    through    text NOT NULL,
    address    text,
    state      text NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'needs connecting')),
    -- Meta's two codes for what the business sells and what the money is for.
    sells_code   text,
    purpose_code text,
    changed_at timestamptz NOT NULL DEFAULT now()
);
COMMENT ON TABLE whatsapp.payment_accounts IS 'Where payments asked for in a chat are paid.';

CREATE TABLE whatsapp.payments (
    order_number text PRIMARY KEY CHECK (order_number <> ''),
    chat       text NOT NULL,
    amount     bigint NOT NULL CHECK (amount >= 0),
    through    text REFERENCES whatsapp.payment_accounts (name)
               ON UPDATE CASCADE ON DELETE SET NULL,
    state      text NOT NULL DEFAULT 'waiting' CHECK (state IN
               ('waiting', 'paid', 'failed', 'not paid in time', 'canceled', 'refunded')),
    at         timestamptz NOT NULL DEFAULT now(),
    why        text,

    number     text NOT NULL,
    currency   text NOT NULL,
    message    text,
    -- What is paid for, and where it goes: products, tax, delivery, discount, address.
    content    jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(content) = 'object'),
    pay_until  timestamptz,
    state_at   timestamptz NOT NULL DEFAULT now(),
    paid_at    timestamptz,
    paid_with  text,
    meta_id    text,
    -- How far the order is, as the customer sees it.
    step       text NOT NULL DEFAULT 'pending',
    step_at    timestamptz NOT NULL DEFAULT now(),
    refunded   bigint NOT NULL DEFAULT 0 CHECK (refunded >= 0 AND refunded <= amount),
    -- Each refund: [{"amount": 100, "state": "on its way", "at": 0, "id": "..."}].
    refunds    jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(refunds) = 'array'),
    FOREIGN KEY (chat, number) REFERENCES whatsapp.chats (id, number)
        ON UPDATE CASCADE ON DELETE CASCADE
);
COMMENT ON TABLE whatsapp.payments IS 'Every payment asked for in a chat.';
CREATE INDEX payments_newest ON whatsapp.payments (at DESC, order_number);
CREATE INDEX payments_chat ON whatsapp.payments (chat, at DESC);
CREATE INDEX payments_open ON whatsapp.payments (pay_until) WHERE state IN ('waiting', 'failed');

ALTER TABLE whatsapp.payment_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_any_number ON whatsapp.payment_accounts
    USING (EXISTS (SELECT 1 FROM whatsapp.numbers));
CREATE POLICY blank ON whatsapp.payment_accounts TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.payment_accounts TO blank_core;

ALTER TABLE whatsapp.payments ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_their_numbers ON whatsapp.payments
    USING (number IN (SELECT n.name FROM whatsapp.numbers n));
CREATE POLICY blank ON whatsapp.payments TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.payments TO blank_core;

RESET ROLE;
