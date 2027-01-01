-- What a web page says of itself, for the small card under a link. Blank reads a page once, and
-- only after a message of the business with its address went out.
CREATE TABLE blank_core.whatsapp_pages (
    address text PRIMARY KEY CHECK (address <> ''),
    title   text NOT NULL CHECK (title <> ''),
    text    text NOT NULL DEFAULT '',
    -- Where its picture lies in the workspace's files folder.
    picture text,
    read_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX whatsapp_pages_picture ON blank_core.whatsapp_pages (picture)
    WHERE picture IS NOT NULL;
REVOKE ALL ON TABLE blank_core.whatsapp_pages FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_pages FROM org;

SET LOCAL ROLE org;

-- The address of the page whose card stands under the message.
ALTER TABLE whatsapp.messages ADD COLUMN page text;
CREATE INDEX messages_page ON whatsapp.messages (page) WHERE page IS NOT NULL;

RESET ROLE;
