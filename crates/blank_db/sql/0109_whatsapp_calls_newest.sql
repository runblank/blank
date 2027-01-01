-- A call is the newest line of its chat as a message is. A customer's call, and ours that
-- they answered, opens the 24 hours; a call back or an answer settles the missed ones.
SET LOCAL ROLE org;

CREATE FUNCTION whatsapp.call_moved() RETURNS trigger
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
           waiting = NEW.missed, in_list = true
     WHERE c.id = NEW.chat AND (NEW.started_at >= c.last_at OR NOT c.in_list);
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

CREATE TRIGGER call_came AFTER INSERT ON whatsapp.calls
    FOR EACH ROW EXECUTE FUNCTION whatsapp.call_moved();
CREATE TRIGGER call_moved AFTER UPDATE OF state, answered ON whatsapp.calls
    FOR EACH ROW EXECUTE FUNCTION whatsapp.call_moved();

CREATE FUNCTION whatsapp.missed_call_answered() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.calls k SET missed = false
     WHERE k.chat = NEW.chat AND k.missed AND k.started_at < NEW.at;
    RETURN NULL;
END
$$;

CREATE TRIGGER missed_call_answered AFTER INSERT ON whatsapp.messages
    FOR EACH ROW WHEN (NOT NEW.from_customer AND NEW.campaign IS NULL)
    EXECUTE FUNCTION whatsapp.missed_call_answered();

RESET ROLE;
