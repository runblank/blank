-- A template's name has up to 512 small letters, numbers and _. Postgres can't count that far
-- in a pattern, so its length is checked by itself.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.templates
    DROP CONSTRAINT templates_name_check,
    ADD CONSTRAINT templates_name_check
        CHECK (name ~ '^[a-z0-9_]+$' AND length(name) <= 512);

RESET ROLE;
