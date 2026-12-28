-- Readings of mail by the AI: the workspace's one queue, the addresses each person
-- keeps switched off for their own mailbox, and the fingerprints already noted or read.
-- Only Blank's own role reaches these tables; neither org nor any person's login has
-- rights on them.

CREATE TABLE blank_core.mail_readings (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    person      text NOT NULL REFERENCES blank_core.mail_accounts (person) ON DELETE CASCADE,
    thread_id   bigint NOT NULL REFERENCES blank_core.mail_threads (id) ON DELETE CASCADE,
    -- The newest email the reading is for.
    fingerprint text NOT NULL,
    newest_time timestamptz NOT NULL,
    -- waiting, under_way, read (the reading was made), done (nothing was read),
    -- or failed after its last try.
    status      text NOT NULL DEFAULT 'waiting'
                CHECK (status IN ('waiting', 'under_way', 'read', 'done', 'failed')),
    -- A person pressed the button for this thread; buttons go before the rest.
    manual      boolean NOT NULL DEFAULT false,
    -- An address to add to a record when the button asked for it.
    add_address text,
    wait_until  timestamptz NOT NULL DEFAULT now(),
    later_count integer NOT NULL DEFAULT 0 CHECK (later_count >= 0),
    fail_count  integer NOT NULL DEFAULT 0 CHECK (fail_count >= 0),
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX mail_readings_due ON blank_core.mail_readings
    (status, wait_until, manual DESC, created_at, id);
CREATE UNIQUE INDEX mail_readings_waiting_thread ON blank_core.mail_readings (person, thread_id)
    WHERE status = 'waiting';
CREATE INDEX mail_readings_under_way ON blank_core.mail_readings (fingerprint)
    WHERE status IN ('waiting', 'under_way');

-- One row for every email fingerprint that was ever noted or read, so two mailboxes
-- bringing the same email at once note it once.
CREATE TABLE blank_core.mail_reading_fingerprints (
    fingerprint text PRIMARY KEY,
    person      text NOT NULL CHECK (person <> ''),
    read        boolean NOT NULL DEFAULT false,
    noted_at    timestamptz NOT NULL DEFAULT now()
);

-- An address a person switched off for their own mailbox. An address with no row is on.
CREATE TABLE blank_core.mail_ai_addresses (
    person   text NOT NULL CHECK (person <> ''),
    address  text NOT NULL CHECK (address <> '' AND address = lower(address)),
    may_read boolean NOT NULL,
    PRIMARY KEY (person, address)
);

-- When somebody's place in the workspace is gone, their readings go too.
CREATE FUNCTION blank_core.mail_reading_person_left() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
BEGIN
    IF NEW.left_at IS NOT NULL AND OLD.left_at IS NULL THEN
        DELETE FROM blank_core.mail_readings WHERE person = NEW.login;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER mail_readings_person_left
AFTER UPDATE OF left_at ON blank_core.people
FOR EACH ROW WHEN (NEW.left_at IS NOT NULL AND OLD.left_at IS NULL)
EXECUTE FUNCTION blank_core.mail_reading_person_left();

REVOKE ALL ON TABLE blank_core.mail_readings, blank_core.mail_reading_fingerprints,
    blank_core.mail_ai_addresses FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.mail_readings, blank_core.mail_reading_fingerprints,
    blank_core.mail_ai_addresses FROM org;
REVOKE ALL ON FUNCTION blank_core.mail_reading_person_left() FROM PUBLIC;
REVOKE ALL ON FUNCTION blank_core.mail_reading_person_left() FROM org;
