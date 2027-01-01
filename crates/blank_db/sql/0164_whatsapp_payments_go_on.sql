-- A payment and the steps of an order follow the messages that ask for it and tell of it, and
-- Blank knows when to ask Meta how a payment stands.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.payment_accounts
    DROP CONSTRAINT payment_accounts_state_check,
    ADD CONSTRAINT payment_accounts_state_check
        CHECK (state IN ('active', 'needs connecting', 'needs testing'));

ALTER TABLE whatsapp.payments
    -- How often it was asked for. Meta takes every order number only once, so the second time
    -- it has another one there.
    ADD COLUMN times integer NOT NULL DEFAULT 1,
    ADD COLUMN reference text GENERATED ALWAYS AS (
        CASE WHEN times = 1 THEN order_number
             ELSE left(order_number, 34 - length(times::text)) || '-' || times::text
        END) STORED,
    -- When Meta is asked next how it stands. Empty when nothing more is expected.
    ADD COLUMN ask_at timestamptz,
    -- The row of the owner's list that it belongs to.
    ADD COLUMN list text,
    ADD COLUMN row jsonb;
CREATE INDEX payments_reference ON whatsapp.payments (reference);
CREATE INDEX payments_ask ON whatsapp.payments (ask_at) WHERE ask_at IS NOT NULL;
CREATE INDEX payments_message ON whatsapp.payments (message);

-- The order that a message asks to be paid, or the news about one that it brings.
CREATE FUNCTION whatsapp.order_in(kind text, content jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE
SET search_path = pg_catalog, pg_temp
AS $$
    SELECT CASE
        WHEN kind IN ('payment', 'order_status') THEN content
        WHEN kind = 'template' AND content->'special'->>'kind' IN ('payment', 'order_status')
            THEN content->'special'
    END
$$;
GRANT EXECUTE ON FUNCTION whatsapp.order_in(text, jsonb) TO PUBLIC;

-- Written as whoever sends the message, so only somebody who may ask for payments does.
CREATE FUNCTION whatsapp.order_sent() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    sent jsonb := whatsapp.order_in(NEW.kind, NEW.content);
    far text := lower(sent->>'state');
BEGIN
    IF sent->>'kind' = 'payment' THEN
        INSERT INTO whatsapp.payments AS p
               (order_number, chat, number, amount, currency, through, message, content,
                pay_until, ask_at)
        VALUES (sent->>'order', NEW.chat, NEW.number, (sent->'total'->>'amount')::bigint,
                sent->'total'->>'currency',
                (SELECT a.name FROM whatsapp.payment_accounts a WHERE a.name = sent->>'through'),
                NEW.id, sent - ARRAY['kind', 'text', 'footer'],
                to_timestamp((sent->>'pay_before')::bigint), now() + interval '2 minutes')
            ON CONFLICT (order_number) DO NOTHING;
        -- Among many messages of a campaign it goes on, and Meta doesn't take that one.
        IF NOT FOUND AND NEW.campaign IS NULL THEN
            RAISE unique_violation USING MESSAGE = 'this order number was used before';
        END IF;
    ELSIF sent->>'kind' = 'order_status' THEN
        UPDATE whatsapp.payments p SET step = far, step_at = now()
         WHERE p.order_number = sent->>'order' AND p.chat = NEW.chat
           AND p.step NOT IN ('completed', 'canceled');
        IF FOUND AND far = 'canceled' THEN
            UPDATE whatsapp.payments p
               SET state = 'canceled', state_at = now(), ask_at = now() + interval '1 minute'
             WHERE p.order_number = sent->>'order'
               AND p.state IN ('waiting', 'failed', 'not paid in time');
        END IF;
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER order_sent AFTER INSERT ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.kind IN ('payment', 'order_status', 'template') AND NOT NEW.from_customer)
    EXECUTE FUNCTION whatsapp.order_sent();

-- A message that failed told the customer nothing, and one that goes again tells it once more.
CREATE FUNCTION whatsapp.order_sent_again() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    sent jsonb := whatsapp.order_in(NEW.kind, NEW.content);
    last text;
BEGIN
    IF sent->>'kind' = 'payment' AND NEW.state = 'sending' THEN
        UPDATE whatsapp.payments p
           SET times = p.times + (OLD.meta_id IS NOT NULL)::int,
               state = CASE WHEN p.state = 'not paid in time' THEN 'waiting' ELSE p.state END,
               pay_until = to_timestamp((sent->>'pay_before')::bigint),
               ask_at = now() + interval '2 minutes'
         WHERE p.message = NEW.id AND p.state IN ('waiting', 'not paid in time');
    ELSIF sent->>'kind' = 'order_status' THEN
        SELECT lower(o->>'state') INTO last
          FROM whatsapp.messages m, whatsapp.order_in(m.kind, m.content) o
         WHERE m.chat = NEW.chat AND m.kind IN ('order_status', 'template')
           AND NOT m.from_customer AND m.state IS DISTINCT FROM 'failed'
           AND o->>'kind' = 'order_status' AND o->>'order' = sent->>'order'
         ORDER BY m.at DESC, m.place DESC LIMIT 1;
        UPDATE whatsapp.payments p
           SET step = coalesce(last, 'pending'), step_at = now(),
               state = CASE
                   WHEN last = 'canceled' AND p.state IN ('waiting', 'failed', 'not paid in time')
                       THEN 'canceled'
                   WHEN last IS DISTINCT FROM 'canceled' AND p.state = 'canceled' THEN 'waiting'
                   ELSE p.state END,
               ask_at = now()
         WHERE p.order_number = sent->>'order' AND p.chat = NEW.chat
           AND p.step IS DISTINCT FROM coalesce(last, 'pending');
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER order_sent_again AFTER UPDATE OF state ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.kind IN ('payment', 'order_status', 'template')
        AND NOT NEW.from_customer AND (OLD.state = 'failed') IS DISTINCT FROM (NEW.state = 'failed'))
    EXECUTE FUNCTION whatsapp.order_sent_again();

RESET ROLE;
