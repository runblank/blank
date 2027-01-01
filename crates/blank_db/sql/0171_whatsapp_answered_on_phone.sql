-- Whoever answers on the phone has seen what the customer wrote before, also when Meta brings
-- the answer first and the customer's messages later.
SET LOCAL ROLE org;

CREATE OR REPLACE FUNCTION whatsapp.message_came() RETURNS trigger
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
    -- What Blank sends is 'sending' at first. Meta's moments are whole seconds, so what came in
    -- the same one may have come after the answer.
    ELSIF NEW.campaign IS NULL AND NEW.state IS DISTINCT FROM 'sending' THEN
        UPDATE whatsapp.chats c
           SET seen_at = NEW.at - interval '1 second',
               unread = CASE c.unread WHEN 0 THEN 0 ELSE
                            (SELECT count(*) FROM whatsapp.messages m
                              WHERE m.chat = c.id AND m.at >= NEW.at AND m.from_customer
                                AND m.kind NOT IN ('system', 'group_news')) END
          FROM whatsapp.numbers n
         WHERE c.id = NEW.chat AND n.name = c.number AND NEW.at >= n.connected_at
           AND NEW.at - interval '1 second' > coalesce(c.seen_at, '-infinity');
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

RESET ROLE;
