-- What replaces a template that Meta has already, until it is submitted. Meanwhile the
-- template goes on as it is.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.templates
    ADD COLUMN edit jsonb CHECK (jsonb_typeof(edit) = 'object');

RESET ROLE;

-- The templates that were deleted after Meta had approved them. Meta keeps their names for
-- 30 days. Only Blank's own role reaches them.
CREATE TABLE blank_core.whatsapp_deleted_templates (
    name       text NOT NULL,
    language   text NOT NULL,
    deleted_at timestamptz NOT NULL,
    PRIMARY KEY (name, language)
);

REVOKE ALL ON TABLE blank_core.whatsapp_deleted_templates FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_deleted_templates FROM org;
