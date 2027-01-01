-- An answer of a flow can have many files, and each is fetched by itself.
ALTER TABLE blank_core.whatsapp_files
    DROP CONSTRAINT whatsapp_files_message_key,
    ADD CONSTRAINT whatsapp_files_message UNIQUE (message, at_meta);

SET LOCAL ROLE org;

-- The id of the list that the row is in. The flow can send its answers to another one later.
ALTER TABLE whatsapp.flow_answers ADD COLUMN list text;

RESET ROLE;
