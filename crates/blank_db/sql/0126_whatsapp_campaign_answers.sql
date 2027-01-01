-- Most of what customers write answers no campaign. Then nothing of a campaign is touched,
-- and no figures are counted.
SET LOCAL ROLE org;

CREATE OR REPLACE FUNCTION whatsapp.campaign_answered() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    newest record;
BEGIN
    SELECT campaign, place, replied_at INTO newest
      FROM whatsapp.campaign_people
     WHERE chat = NEW.chat AND sent_at <= NEW.at AND sent_at > NEW.at - interval '7 days'
     ORDER BY sent_at DESC LIMIT 1;
    IF FOUND AND newest.replied_at IS NULL THEN
        UPDATE whatsapp.campaign_people p SET replied_at = NEW.at
         WHERE p.campaign = newest.campaign AND p.place = newest.place
           AND p.replied_at IS NULL;
    END IF;
    RETURN NULL;
END
$$;

RESET ROLE;
