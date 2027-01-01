-- Who is in a group is read at Meta once, and then Meta tells who comes and goes. As long as
-- this is empty, that reading hasn't worked yet.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.groups ADD COLUMN people_read_at timestamptz;

RESET ROLE;
