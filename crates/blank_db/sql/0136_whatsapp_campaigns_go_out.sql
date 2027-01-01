-- What a campaign needs to go out by itself.
SET LOCAL ROLE org;

-- The id of its list, which stays when the list gets another name. Who started it, whose
-- rights decide about that list when it goes out later, and whether an agent did it for
-- them. And the most one delivery may cost, when that is lower than in its template.
ALTER TABLE whatsapp.campaigns
    ADD COLUMN list_id text,
    ADD COLUMN login text,
    ADD COLUMN started_by text,
    ADD COLUMN by_agent boolean NOT NULL DEFAULT false,
    ADD COLUMN highest_price numeric(14, 4) CHECK (highest_price > 0);

-- It goes out later with the rights of whoever started it. So nobody can let one wait in
-- somebody else's name, or change one that waits like that.
CREATE POLICY in_their_own_name ON whatsapp.campaigns AS RESTRICTIVE
    USING (true)
    WITH CHECK (state <> 'scheduled' OR login IS NULL OR login = session_user
                OR session_user = 'blank_core');

-- When it was somebody's turn. Nobody is taken twice.
ALTER TABLE whatsapp.campaign_people ADD COLUMN taken_at timestamptz;
CREATE INDEX campaign_people_next ON whatsapp.campaign_people (campaign, place)
    WHERE state = 'waiting' AND taken_at IS NULL;

-- When a campaign's message was handed to Meta. One that was, and that Meta said nothing
-- about, may have arrived, so it doesn't go a second time by itself.
ALTER TABLE whatsapp.messages ADD COLUMN handed_at timestamptz;
CREATE INDEX messages_on_their_way ON whatsapp.messages (campaign)
    WHERE campaign IS NOT NULL AND state IN ('sending', 'held');

-- Why a message didn't arrive, in the one word that people are counted by.
CREATE FUNCTION whatsapp.reason_of(error integer) RETURNS text
LANGUAGE sql IMMUTABLE
SET search_path = pg_catalog
AS $$
    SELECT CASE error
        WHEN 131026 THEN 'not_on_whats_app'
        WHEN 131049 THEN 'held_back'
        WHEN 130472 THEN 'held_back'
        WHEN 131050 THEN 'offers_stopped'
        WHEN 131066 THEN 'price'
        WHEN 132015 THEN 'template_paused'
        WHEN 132016 THEN 'template_disabled'
        WHEN 131042 THEN 'no_money'
        WHEN 131031 THEN 'locked'
        WHEN 131048 THEN 'too_many_people'
        ELSE 'other' END
$$;

CREATE OR REPLACE FUNCTION whatsapp.campaign_message_moved() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    -- What Meta holds or never took wasn't sent. Whoever gets it on a second try keeps the
    -- reason of the first one.
    UPDATE whatsapp.campaign_people p
       SET state = NEW.state, why = NEW.why,
           reason = CASE WHEN NEW.state = 'failed' THEN whatsapp.reason_of(NEW.error)
                         WHEN p.reason IN ('held_back', 'price') THEN p.reason END,
           sent_at = CASE WHEN NEW.state = 'held'
                            OR NEW.state = 'failed' AND NEW.meta_id IS NULL THEN NULL
                          ELSE coalesce(p.sent_at, NEW.handed_at, NEW.at) END,
           delivered_at = NEW.delivered_at, read_at = NEW.read_at, failed_at = NEW.failed_at,
           try_again_at = NEW.try_again_at
     WHERE p.message = NEW.id;
    RETURN NULL;
END
$$;

RESET ROLE;
