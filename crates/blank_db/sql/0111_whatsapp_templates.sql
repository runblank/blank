-- Blank's own copy of the templates at Meta, with drafts Meta hasn't seen.
SET LOCAL ROLE org;

-- Templates whose results are read together.
CREATE TABLE whatsapp.template_groups (
    name      text PRIMARY KEY CHECK (name <> ''),
    note      text NOT NULL DEFAULT '',
    edited_at timestamptz NOT NULL DEFAULT now(),
    meta_id   text UNIQUE
);
COMMENT ON TABLE whatsapp.template_groups IS 'Groups of templates whose results are read together.';

CREATE TABLE whatsapp.templates (
    name        text NOT NULL CHECK (name ~ '^[a-z0-9_]{1,512}$'),
    language    text NOT NULL CHECK (language <> ''),
    category    text NOT NULL CHECK (category IN ('Utility', 'Marketing', 'Authentication')),
    state       text NOT NULL DEFAULT 'draft' CHECK (state IN
                ('draft', 'in review', 'active', 'paused', 'disabled', 'rejected', 'archived')),
    why         text,
    text        text NOT NULL DEFAULT '',
    -- A sample for each variable: {"1": "Chris"}.
    variables   jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(variables) = 'object'),
    -- Its header, footer and buttons.
    parts       jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(parts) = 'object'),
    group_name  text REFERENCES whatsapp.template_groups (name)
                ON UPDATE CASCADE ON DELETE SET NULL,
    sendable_again_at timestamptz,
    editable_again_at timestamptz,
    sent        bigint NOT NULL DEFAULT 0,
    read        bigint NOT NULL DEFAULT 0,
    tapped      bigint NOT NULL DEFAULT 0,
    -- Where Meta moves it, and when.
    moves_to    text,
    moves_on    timestamptz,

    meta_id     text UNIQUE,
    -- The whole template as the form holds it.
    content     jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(content) = 'object'),
    kind        text NOT NULL DEFAULT '',
    quality     text CHECK (quality IN ('High', 'Medium', 'Low', 'pending')),
    delivered   bigint NOT NULL DEFAULT 0,
    state_at    timestamptz NOT NULL DEFAULT now(),
    edited_at   timestamptz NOT NULL DEFAULT now(),
    -- Each edit Meta counts, the newest last.
    edits       timestamptz[] NOT NULL DEFAULT '{}',
    used_at     timestamptz,
    -- When Meta moved it from another category, and from which.
    moved_from  text,
    moved_at    timestamptz,
    PRIMARY KEY (name, language)
);
COMMENT ON TABLE whatsapp.templates IS 'The owner''s templates.';

CREATE INDEX templates_edited ON whatsapp.templates (edited_at DESC, name, language);
CREATE INDEX templates_state ON whatsapp.templates (state, edited_at DESC, name, language);
CREATE INDEX templates_used ON whatsapp.templates (used_at DESC) WHERE used_at IS NOT NULL;
CREATE INDEX templates_group ON whatsapp.templates (group_name) WHERE group_name IS NOT NULL;

ALTER TABLE whatsapp.template_groups ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_any_number ON whatsapp.template_groups
    USING (EXISTS (SELECT 1 FROM whatsapp.numbers));
CREATE POLICY blank ON whatsapp.template_groups TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.template_groups TO blank_core;

ALTER TABLE whatsapp.templates ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_any_number ON whatsapp.templates
    USING (EXISTS (SELECT 1 FROM whatsapp.numbers));
CREATE POLICY blank ON whatsapp.templates TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.templates TO blank_core;

RESET ROLE;
