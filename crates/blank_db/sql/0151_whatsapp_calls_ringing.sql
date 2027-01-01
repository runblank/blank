-- While a customer's call rings, nobody has answered them yet: what waited before still waits.
-- And a call that somebody took ends the count of calls in a row that nobody answered, also
-- when Meta tells so only after its end.
SET LOCAL ROLE org;

CREATE OR REPLACE FUNCTION whatsapp.call_moved() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    only_rings boolean := NEW.from_customer AND NEW.state = 'ringing';
BEGIN
    IF NEW.from_customer OR NEW.answered THEN
        UPDATE whatsapp.chats c
           SET can_write_until = greatest(c.can_write_until, NEW.started_at + interval '24 hours')
         WHERE c.id = NEW.chat;
    END IF;
    UPDATE whatsapp.chats c
       SET last_at = NEW.started_at, last_call = NEW.id, last_message = NULL,
           waiting = CASE WHEN only_rings THEN c.waiting ELSE NEW.missed END
     WHERE c.id = NEW.chat
       AND (NEW.started_at >= c.last_at OR coalesce(c.last_message, c.last_call) IS NULL);
    IF NOT NEW.missed AND NOT only_rings THEN
        UPDATE whatsapp.calls k SET missed = false
         WHERE k.chat = NEW.chat AND k.missed AND k.started_at < NEW.started_at;
    END IF;
    -- Meta counts our calls in a row that nobody answered.
    IF NEW.answered THEN
        UPDATE whatsapp.chats c SET unanswered_calls = 0
         WHERE c.id = NEW.chat AND c.unanswered_calls > 0;
    ELSIF NEW.state = 'ended' AND NOT NEW.from_customer
          AND (TG_OP = 'INSERT' OR OLD.state <> 'ended') THEN
        UPDATE whatsapp.chats c SET unanswered_calls = c.unanswered_calls + 1
         WHERE c.id = NEW.chat;
    END IF;
    RETURN NULL;
END
$$;

RESET ROLE;
