-- Links that open a chat and links that open a call are one list. In each list a name is there
-- once, however it is written.
SET LOCAL ROLE org;

CREATE UNIQUE INDEX links_name_once ON whatsapp.links
    ((CASE kind WHEN 'call' THEN 'chat' ELSE kind END), lower(name));

RESET ROLE;
