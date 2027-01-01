-- A campaign's figures follow from its people, and its people from their messages.
SET LOCAL ROLE org;

CREATE FUNCTION whatsapp.campaign_people_moved() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    added text := 'SELECT campaign, 1 AS n, state, sent_at, delivered_at, read_at, replied_at FROM now_there a';
    gone  text := 'SELECT campaign, -1 AS n, state, sent_at, delivered_at, read_at, replied_at FROM there_before b';
BEGIN
    -- Only the difference is counted, so a campaign with many people stays quick. A new
    -- name of the campaign changes every row and no figure.
    IF TG_OP = 'UPDATE' THEN
        added := added || ' WHERE EXISTS (SELECT 1 FROM there_before b'
                       || ' WHERE b.campaign = a.campaign AND b.place = a.place)';
        gone := gone || ' WHERE EXISTS (SELECT 1 FROM now_there a'
                     || ' WHERE a.campaign = b.campaign AND a.place = b.place)';
    END IF;
    EXECUTE format($sql$
        UPDATE whatsapp.campaigns c
           SET people = c.people + d.people, left_out = c.left_out + d.left_out,
               sent = c.sent + d.sent, delivered = c.delivered + d.delivered,
               read = c.read + d.read, replied = c.replied + d.replied, failed = c.failed + d.failed
          FROM (SELECT campaign,
                       coalesce(sum(n) FILTER (WHERE state <> 'left out'), 0) AS people,
                       coalesce(sum(n) FILTER (WHERE state = 'left out'), 0) AS left_out,
                       coalesce(sum(n) FILTER (WHERE sent_at IS NOT NULL), 0) AS sent,
                       coalesce(sum(n) FILTER (WHERE delivered_at IS NOT NULL), 0) AS delivered,
                       coalesce(sum(n) FILTER (WHERE read_at IS NOT NULL), 0) AS read,
                       coalesce(sum(n) FILTER (WHERE replied_at IS NOT NULL), 0) AS replied,
                       coalesce(sum(n) FILTER (WHERE state = 'failed'), 0) AS failed
                  FROM (%s) p GROUP BY campaign) d
         WHERE c.name = d.campaign
           AND (d.people, d.left_out, d.sent, d.delivered, d.read, d.replied, d.failed)
               <> (0, 0, 0, 0, 0, 0, 0)
    $sql$, CASE TG_OP WHEN 'INSERT' THEN added WHEN 'DELETE' THEN gone
                      ELSE added || ' UNION ALL ' || gone END);
    RETURN NULL;
END
$$;

CREATE TRIGGER people_added AFTER INSERT ON whatsapp.campaign_people
    REFERENCING NEW TABLE AS now_there
    FOR EACH STATEMENT EXECUTE FUNCTION whatsapp.campaign_people_moved();
CREATE TRIGGER people_gone AFTER DELETE ON whatsapp.campaign_people
    REFERENCING OLD TABLE AS there_before
    FOR EACH STATEMENT EXECUTE FUNCTION whatsapp.campaign_people_moved();
CREATE TRIGGER people_moved AFTER UPDATE ON whatsapp.campaign_people
    REFERENCING NEW TABLE AS now_there OLD TABLE AS there_before
    FOR EACH STATEMENT EXECUTE FUNCTION whatsapp.campaign_people_moved();

CREATE FUNCTION whatsapp.campaign_message_moved() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.campaign_people p
       SET state = NEW.state, why = NEW.why, delivered_at = NEW.delivered_at,
           read_at = NEW.read_at, failed_at = NEW.failed_at, try_again_at = NEW.try_again_at
     WHERE p.message = NEW.id;
    RETURN NULL;
END
$$;
CREATE TRIGGER campaign_message_moved AFTER UPDATE OF state ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.campaign IS NOT NULL AND NEW.state IS DISTINCT FROM OLD.state
                       AND NEW.state <> 'sending')
    EXECUTE FUNCTION whatsapp.campaign_message_moved();

-- Whoever writes within a week of a campaign's message has replied to it.
CREATE FUNCTION whatsapp.campaign_answered() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.campaign_people p SET replied_at = NEW.at
      FROM (SELECT campaign, place FROM whatsapp.campaign_people
             WHERE chat = NEW.chat AND sent_at <= NEW.at AND sent_at > NEW.at - interval '7 days'
             ORDER BY sent_at DESC LIMIT 1) newest
     WHERE p.campaign = newest.campaign AND p.place = newest.place AND p.replied_at IS NULL;
    RETURN NULL;
END
$$;
CREATE TRIGGER campaign_answered AFTER INSERT ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.from_customer AND NEW.kind NOT IN ('system', 'group_news'))
    EXECUTE FUNCTION whatsapp.campaign_answered();

RESET ROLE;
