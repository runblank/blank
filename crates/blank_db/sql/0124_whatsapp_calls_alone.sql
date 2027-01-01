-- Somebody who only called stands among the calls. The list of chats has whoever wrote or was
-- written to, and searching finds the others.
SET LOCAL ROLE org;

CREATE OR REPLACE FUNCTION whatsapp.call_moved() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.from_customer OR NEW.answered THEN
        UPDATE whatsapp.chats c
           SET can_write_until = greatest(c.can_write_until, NEW.started_at + interval '24 hours')
         WHERE c.id = NEW.chat;
    END IF;
    UPDATE whatsapp.chats c
       SET last_at = NEW.started_at, last_call = NEW.id, last_message = NULL,
           waiting = NEW.missed
     WHERE c.id = NEW.chat
       AND (NEW.started_at >= c.last_at OR coalesce(c.last_message, c.last_call) IS NULL);
    IF NOT NEW.missed THEN
        UPDATE whatsapp.calls k SET missed = false
         WHERE k.chat = NEW.chat AND k.missed AND k.started_at < NEW.started_at;
    END IF;
    -- Meta counts our calls in a row that nobody answered.
    IF NEW.state = 'ended' AND (TG_OP = 'INSERT' OR OLD.state <> 'ended') THEN
        UPDATE whatsapp.chats c
           SET unanswered_calls = CASE WHEN NEW.answered THEN 0
                                       WHEN NEW.from_customer THEN c.unanswered_calls
                                       ELSE c.unanswered_calls + 1 END
         WHERE c.id = NEW.chat;
    END IF;
    RETURN NULL;
END
$$;

RESET ROLE;
