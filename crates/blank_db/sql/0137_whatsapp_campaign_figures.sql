-- Adding up a campaign while many of its people move at once.
SET LOCAL ROLE org;

-- The figures of a campaign move with each of its people, at the very end of a change. So
-- nothing that Meta reports waits for anything else that happens in the same campaign.
CREATE FUNCTION whatsapp.campaign_person_moved() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.campaigns c
       SET people = c.people + (OLD.state = 'left out')::int - (NEW.state = 'left out')::int,
           left_out = c.left_out + (NEW.state = 'left out')::int - (OLD.state = 'left out')::int,
           sent = c.sent + (NEW.sent_at IS NOT NULL)::int - (OLD.sent_at IS NOT NULL)::int,
           delivered = c.delivered + (NEW.delivered_at IS NOT NULL)::int
                                   - (OLD.delivered_at IS NOT NULL)::int,
           read = c.read + (NEW.read_at IS NOT NULL)::int - (OLD.read_at IS NOT NULL)::int,
           replied = c.replied + (NEW.replied_at IS NOT NULL)::int
                               - (OLD.replied_at IS NOT NULL)::int,
           failed = c.failed + (NEW.state = 'failed')::int - (OLD.state = 'failed')::int
     WHERE c.name = NEW.campaign;
    RETURN NULL;
END
$$;
DROP TRIGGER people_moved ON whatsapp.campaign_people;
CREATE CONSTRAINT TRIGGER people_moved AFTER UPDATE ON whatsapp.campaign_people
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW WHEN (
        (OLD.state = 'left out', OLD.sent_at IS NULL, OLD.delivered_at IS NULL,
         OLD.read_at IS NULL, OLD.replied_at IS NULL, OLD.state = 'failed')
        IS DISTINCT FROM
        (NEW.state = 'left out', NEW.sent_at IS NULL, NEW.delivered_at IS NULL,
         NEW.read_at IS NULL, NEW.replied_at IS NULL, NEW.state = 'failed'))
    EXECUTE FUNCTION whatsapp.campaign_person_moved();

RESET ROLE;
