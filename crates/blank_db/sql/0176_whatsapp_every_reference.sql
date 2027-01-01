-- A payment can be asked for several times, and each time the customer gets a card of its own.
-- Whichever of them is paid, the order is paid, so it can go by any reference that it was given.
CREATE INDEX whatsapp_references_order ON blank_core.whatsapp_references (order_number);

CREATE OR REPLACE FUNCTION blank.whatsapp_reference() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    fits text := btrim(regexp_replace(NEW.order_number, '[^A-Za-z0-9_.-]+', '-', 'g'), '-');
    ending text := '';
    n integer := 1;
BEGIN
    IF TG_OP = 'INSERT' OR NEW.times = OLD.times THEN
        PERFORM 1 FROM blank_core.whatsapp_references r
          WHERE r.reference = NEW.reference AND r.order_number = NEW.order_number;
        IF FOUND THEN
            RETURN NEW;
        ELSIF TG_OP = 'UPDATE' THEN
            NEW.reference := OLD.reference;
            RETURN NEW;
        END IF;
    END IF;
    IF fits = '' THEN
        fits := 'order';
    END IF;
    LOOP
        NEW.reference := ltrim(right(fits, 35 - length(ending)), '-') || ending;
        INSERT INTO blank_core.whatsapp_references (reference, order_number)
        VALUES (NEW.reference, NEW.order_number)
            ON CONFLICT DO NOTHING;
        EXIT WHEN FOUND;
        n := n + 1;
        ending := '-' || n;
    END LOOP;
    RETURN NEW;
END
$$;

SET LOCAL ROLE org;

-- Meta can have a message whose answer got lost, so the next time it has to be another reference.
CREATE OR REPLACE FUNCTION whatsapp.order_sent_again() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    sent jsonb := whatsapp.order_in(NEW.kind, NEW.content);
    last text;
BEGIN
    IF sent->>'kind' = 'payment' AND NEW.state = 'sending' THEN
        UPDATE whatsapp.payments p
           SET times = p.times + (OLD.meta_id IS NOT NULL OR OLD.handed_at IS NOT NULL)::int,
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

-- What was paid by an earlier card until now is found once Meta is asked again.
UPDATE whatsapp.payments SET ask_at = now() WHERE times > 1;

RESET ROLE;
