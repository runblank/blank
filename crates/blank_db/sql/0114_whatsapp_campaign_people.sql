-- The people of a campaign with how far each of them got.
SET LOCAL ROLE org;

CREATE TABLE whatsapp.campaign_people (
    campaign   text NOT NULL,
    -- Their place in the audience.
    place      integer NOT NULL,
    number     text NOT NULL,
    person     text NOT NULL DEFAULT '',
    phone      text,
    -- The key of their row in the owner's list, and the values of their message.
    row        jsonb,
    values     jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(values) = 'object'),
    state      text NOT NULL DEFAULT 'waiting' CHECK (state IN
               ('waiting', 'left out', 'accepted', 'held', 'delivered', 'read', 'failed')),
    -- Why they are left out or it failed: in one word to count by, and in words.
    reason     text,
    why        text,
    -- The day it goes out when it takes several.
    goes_out_on  date,
    chat         text,
    message      text,
    sent_at      timestamptz,
    delivered_at timestamptz,
    read_at      timestamptz,
    replied_at   timestamptz,
    failed_at    timestamptz,
    try_again_at timestamptz,
    PRIMARY KEY (campaign, place),
    FOREIGN KEY (campaign, number) REFERENCES whatsapp.campaigns (name, number)
        ON UPDATE CASCADE ON DELETE CASCADE
);
COMMENT ON TABLE whatsapp.campaign_people IS 'The people of each campaign and how far each got.';

CREATE INDEX campaign_people_state ON whatsapp.campaign_people (campaign, state, place);
CREATE INDEX campaign_people_reason ON whatsapp.campaign_people (campaign, reason, place)
    WHERE reason IS NOT NULL;
CREATE INDEX campaign_people_message ON whatsapp.campaign_people (message) WHERE message IS NOT NULL;
CREATE INDEX campaign_people_chat ON whatsapp.campaign_people (chat, sent_at DESC) WHERE chat IS NOT NULL;

ALTER TABLE whatsapp.campaign_people ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_their_numbers ON whatsapp.campaign_people
    USING (number IN (SELECT n.name FROM whatsapp.numbers n));
CREATE POLICY blank ON whatsapp.campaign_people TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.campaign_people TO blank_core;

RESET ROLE;
