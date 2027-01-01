-- The chats in which a customer wrote something that the AI is to read, because the owner
-- has told Blank what to do with such messages. One row for each chat: a reading is about
-- everything new in it. Only Blank's own role reaches this table.
CREATE TABLE blank_core.whatsapp_readings (
    chat       text PRIMARY KEY,
    -- waiting: there is something new. read: there was nothing new since.
    status     text NOT NULL DEFAULT 'waiting'
               CHECK (status IN ('waiting', 'under_way', 'read', 'failed')),
    wait_until timestamptz NOT NULL DEFAULT now(),
    tries      integer NOT NULL DEFAULT 0 CHECK (tries >= 0),
    -- How many readings began within an hour of this moment, so that two machines that
    -- answer each other come to an end.
    hour_began timestamptz NOT NULL DEFAULT now(),
    in_hour    integer NOT NULL DEFAULT 0 CHECK (in_hour >= 0),
    -- The place of the newest message that a reading was given. What came after it is new,
    -- also when the answer to the ones before went out later.
    given      bigint
);
CREATE INDEX whatsapp_readings_due ON blank_core.whatsapp_readings (wait_until)
    WHERE status = 'waiting';

-- Notes the chat of a message that has just come in. Old chats that are being copied are
-- older than the number's connection, and after 24 hours nobody can be answered any more.
-- People write in several short messages, so a reading waits until they pause.
-- A message also counts as come in when Meta gives what it holds only later, and when it
-- still waited to be read while its chat was made one with another.
CREATE FUNCTION blank.whatsapp_came_in() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.kind <> 'unsupported' AND NOT EXISTS (
        SELECT 1 FROM blank_core.whatsapp_readings
         WHERE chat = OLD.chat AND status IN ('waiting', 'under_way')) THEN
        RETURN NULL;
    END IF;
    IF to_regprocedure('org.whatsapp_rules()') IS NOT NULL
       AND NEW.at > now() - interval '24 hours'
       AND EXISTS (SELECT 1 FROM whatsapp.numbers n
                    WHERE n.name = NEW.number AND n.connected_at < NEW.at) THEN
        INSERT INTO blank_core.whatsapp_readings AS r (chat, wait_until)
        VALUES (NEW.chat, now() + interval '8 seconds')
        ON CONFLICT (chat) DO UPDATE
           SET status = 'waiting', wait_until = excluded.wait_until, tries = 0,
               given = CASE WHEN r.given >= NEW.place THEN NEW.place - 1 ELSE r.given END;
    END IF;
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION blank.whatsapp_came_in() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.whatsapp_came_in() TO org;

SET LOCAL ROLE org;
CREATE TRIGGER came_in AFTER INSERT OR UPDATE OF kind, chat ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.from_customer AND NEW.kind <> 'unsupported')
    EXECUTE FUNCTION blank.whatsapp_came_in();
RESET ROLE;
