-- What people did on the website after an offer, by day, as Meta hears it from the website.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.template_days
    ADD COLUMN added_to_cart integer NOT NULL DEFAULT 0,
    ADD COLUMN purchases integer NOT NULL DEFAULT 0,
    ADD COLUMN sales numeric(14, 4) NOT NULL DEFAULT 0;

RESET ROLE;
