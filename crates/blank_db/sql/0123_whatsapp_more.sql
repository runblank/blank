-- What the screens show beside the first columns.
SET LOCAL ROLE org;

-- When Meta read a message written without a template as an offer.
ALTER TABLE whatsapp.chats ADD COLUMN read_as_offer_at timestamptz;

-- When a voice message was played, its words, and in a group how far it got with each
-- member: [{"person": "Ann", "delivered_at": 0, "read_at": 0}].
ALTER TABLE whatsapp.messages
    ADD COLUMN played_at  timestamptz,
    ADD COLUMN transcript text,
    ADD COLUMN members    jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(members) = 'array');

-- Meta checks a campaign where it chooses the people, and can count what they did on the
-- website: {"added_to_cart": 0, "purchases": 0, "sales": 0}.
ALTER TABLE whatsapp.campaigns
    DROP CONSTRAINT campaigns_state_check,
    ADD CONSTRAINT campaigns_state_check CHECK (state IN
        ('draft', 'in review', 'rejected', 'scheduled', 'sending', 'held', 'paused',
         'stopped', 'finished')),
    ADD COLUMN website jsonb CHECK (jsonb_typeof(website) = 'object');

-- Compared with similar businesses, as Meta tells it.
ALTER TABLE whatsapp.templates
    ADD COLUMN compared jsonb CHECK (jsonb_typeof(compared) = 'object');

RESET ROLE;
