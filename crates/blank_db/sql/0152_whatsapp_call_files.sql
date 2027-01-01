-- The files of a call that still lie at Meta: what somebody said after the tone, the recording
-- and what was said, which is a file too. Each is fetched like the file of a message.
ALTER TABLE blank_core.whatsapp_files
    ADD COLUMN call text,
    ADD COLUMN part text CHECK (part IN ('voicemail', 'recording', 'transcript')),
    DROP CONSTRAINT whatsapp_files_check,
    ADD CONSTRAINT whatsapp_files_of_one CHECK (num_nonnulls(message, chat, call) = 1),
    ADD CONSTRAINT whatsapp_files_part CHECK ((call IS NULL) = (part IS NULL)),
    ADD CONSTRAINT whatsapp_files_call UNIQUE (call, part);
