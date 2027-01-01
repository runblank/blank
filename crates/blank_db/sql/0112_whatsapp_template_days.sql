-- What became of each template's messages, day by day, as Meta counts it. Meta keeps 90
-- days; Blank keeps all of them.
SET LOCAL ROLE org;

CREATE TABLE whatsapp.template_days (
    template  text NOT NULL,
    language  text NOT NULL,
    day       date NOT NULL,
    sent      integer NOT NULL DEFAULT 0,
    delivered integer NOT NULL DEFAULT 0,
    read      integer NOT NULL DEFAULT 0,
    replied   integer NOT NULL DEFAULT 0,
    tapped    integer NOT NULL DEFAULT 0,
    blocked   integer NOT NULL DEFAULT 0,
    cost      numeric(14, 4) NOT NULL DEFAULT 0,
    currency  text,
    PRIMARY KEY (template, language, day),
    FOREIGN KEY (template, language) REFERENCES whatsapp.templates (name, language)
        ON UPDATE CASCADE ON DELETE CASCADE
);
COMMENT ON TABLE whatsapp.template_days IS 'The results of each template by day.';

ALTER TABLE whatsapp.template_days ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_any_number ON whatsapp.template_days
    USING (EXISTS (SELECT 1 FROM whatsapp.numbers));
CREATE POLICY blank ON whatsapp.template_days TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.template_days TO blank_core;

RESET ROLE;
