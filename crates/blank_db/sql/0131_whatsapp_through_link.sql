-- The link that somebody came through, on the message that began with its words.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.messages
    ADD COLUMN link bigint REFERENCES whatsapp.links (place) ON DELETE SET NULL;
CREATE INDEX messages_link ON whatsapp.messages (link, chat) WHERE link IS NOT NULL;

RESET ROLE;
