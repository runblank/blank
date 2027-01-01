-- How fast a number may send.
SET LOCAL ROLE org;

-- Meta raises a number that writes to many people from 80 messages a second to 1,000.
ALTER TABLE whatsapp.numbers ADD COLUMN fast boolean NOT NULL DEFAULT false;

RESET ROLE;
