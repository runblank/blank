-- Meta's ids of the files that went up to it, by Meta's id of the number they went up for
-- and by where each lies in the files folder. Meta keeps a file for 30 days. Only Blank's own
-- role reaches them.
CREATE TABLE blank_core.whatsapp_uploads (
    number      text NOT NULL,
    file        text NOT NULL,
    meta_id     text NOT NULL,
    uploaded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (number, file)
);
CREATE INDEX whatsapp_uploads_oldest ON blank_core.whatsapp_uploads (uploaded_at);

REVOKE ALL ON TABLE blank_core.whatsapp_uploads FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_uploads FROM org;
