-- Keeps each chat's newest line, its unread messages, whether it waits for an answer and
-- how long it can be answered, whoever writes the message.
SET LOCAL ROLE org;

CREATE FUNCTION whatsapp.message_came() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    -- News about the chat itself, such as a changed phone number, is not somebody writing.
    IF NEW.kind IN ('system', 'group_news') THEN
        RETURN NULL;
    END IF;
    -- What a customer wrote before the number was connected doesn't open the 24 hours.
    IF NEW.from_customer THEN
        UPDATE whatsapp.chats c
           SET customer_wrote_at = greatest(c.customer_wrote_at, NEW.at),
               can_write_until = CASE WHEN NEW.at >= n.connected_at
                                      THEN greatest(c.can_write_until, NEW.at + interval '24 hours')
                                      ELSE c.can_write_until END,
               unread = c.unread + CASE WHEN NEW.at >= n.connected_at
                                         AND NEW.at > coalesce(c.seen_at, '-infinity')
                                        THEN 1 ELSE 0 END
          FROM whatsapp.numbers n
         WHERE c.id = NEW.chat AND n.name = c.number;
    END IF;
    -- A campaign's message doesn't move a chat that is in the list already. Whoever
    -- answers has seen what came before.
    UPDATE whatsapp.chats c
       SET last_at = NEW.at, last_message = NEW.id, last_call = NULL,
           waiting = NEW.from_customer,
           unread = CASE WHEN NEW.from_customer OR NEW.campaign IS NOT NULL
                         THEN c.unread ELSE 0 END,
           in_list = c.in_list OR NEW.campaign IS NULL
     WHERE c.id = NEW.chat
       AND CASE WHEN c.in_list THEN NEW.campaign IS NULL AND NEW.at >= c.last_at
                ELSE NEW.campaign IS NULL OR c.last_message IS NULL OR NEW.at >= c.last_at END;
    RETURN NULL;
END
$$;

CREATE TRIGGER message_came AFTER INSERT ON whatsapp.messages
    FOR EACH ROW EXECUTE FUNCTION whatsapp.message_came();

RESET ROLE;
