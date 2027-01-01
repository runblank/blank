-- Who handed over the files that lie in a folder of WhatsApp's files. Until a message or
-- something else has such a file, only they may open it.
CREATE TABLE blank_core.whatsapp_handed_over (
    folder text PRIMARY KEY CHECK (folder <> ''),
    login  text NOT NULL,
    at     timestamptz NOT NULL DEFAULT now()
);
REVOKE ALL ON TABLE blank_core.whatsapp_handed_over FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_handed_over FROM org;

SET LOCAL ROLE org;

-- Where the files lie that a message or a template has. The pictures of products aren't among
-- them, because they belong to the catalog.
CREATE FUNCTION whatsapp.files_in(content jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE PARALLEL SAFE
SET search_path = pg_catalog, pg_temp
AS $$
    SELECT jsonb_path_query_array(content, '$.**.file.path')
        || jsonb_path_query_array(content, '$.photo.path')
        || jsonb_path_query_array(content, '$.answers[*].answer.value[*].path')
$$;
GRANT EXECUTE ON FUNCTION whatsapp.files_in(jsonb) TO PUBLIC;

-- To find what a file belongs to.
CREATE INDEX messages_files ON whatsapp.messages USING gin (whatsapp.files_in(content))
    WHERE whatsapp.files_in(content) <> '[]';
CREATE INDEX calls_recording ON whatsapp.calls (recording) WHERE recording IS NOT NULL;
CREATE INDEX calls_voicemail_file ON whatsapp.calls (voicemail_file)
    WHERE voicemail_file IS NOT NULL;
CREATE INDEX chats_ad_picture ON whatsapp.chats ((ad->'picture'->>'path'))
    WHERE ad->'picture'->>'path' IS NOT NULL;

RESET ROLE;
