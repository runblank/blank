-- A flow can also be changed at Meta. What was changed here and not published yet wins.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.flows
    ADD COLUMN edited_here boolean NOT NULL DEFAULT false;

RESET ROLE;
