-- A group brings its own chat. And what Meta was asked about a group or somebody in it stands
-- here until Meta says how it went, which it does later.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.groups
    -- Meta's id of what it was asked last, and 'asked' until Meta gave one.
    ADD COLUMN request   text,
    -- The photo it has once Meta takes it.
    ADD COLUMN new_photo text,
    -- When Meta last changed its name, photo or what it is for.
    ADD COLUMN changed_at timestamptz;

ALTER TABLE whatsapp.group_members
    ADD COLUMN waits text CHECK (waits IN ('approve', 'reject', 'remove')),
    DROP CONSTRAINT group_members_state_check,
    ADD CONSTRAINT group_members_state_check CHECK (state IN
        ('in', 'asked to join', 'left', 'removed', 'turned away', 'took it back'));

-- The id of a group is the one of its chat, so the chat is there first.
CREATE FUNCTION whatsapp.group_begins() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    INSERT INTO whatsapp.chats AS c (person, number, is_group, meta_id, in_list)
    VALUES (NEW.name, NEW.number, true, NEW.meta_id, true)
    RETURNING c.id INTO NEW.id;
    RETURN NEW;
END
$$;
CREATE TRIGGER group_begins BEFORE INSERT ON whatsapp.groups
    FOR EACH ROW WHEN (NEW.id = '') EXECUTE FUNCTION whatsapp.group_begins();

-- Its chat is called the same. One that Meta never made leaves no chat behind.
CREATE FUNCTION whatsapp.chat_follows_group() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        DELETE FROM whatsapp.chats c WHERE c.id = OLD.id;
    ELSE
        UPDATE whatsapp.chats c SET person = NEW.name, meta_id = NEW.meta_id WHERE c.id = NEW.id;
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER chat_follows_group AFTER UPDATE OF name, meta_id ON whatsapp.groups
    FOR EACH ROW EXECUTE FUNCTION whatsapp.chat_follows_group();
CREATE TRIGGER chat_goes_with_group AFTER DELETE ON whatsapp.groups
    FOR EACH ROW WHEN (OLD.state = 'failed') EXECUTE FUNCTION whatsapp.chat_follows_group();

-- A line about the group itself, such as who joined, is nothing that somebody wrote.
DROP TRIGGER came_in ON whatsapp.messages;
CREATE TRIGGER came_in AFTER INSERT OR UPDATE OF kind, chat ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.from_customer AND NEW.kind NOT IN ('unsupported', 'group_news'))
    EXECUTE FUNCTION blank.whatsapp_came_in();

RESET ROLE;
