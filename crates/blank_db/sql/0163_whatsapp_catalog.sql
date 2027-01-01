-- What Meta was given of each product of the catalog, so that only what changes goes there, and
-- goes on after a restart.
CREATE TABLE blank_core.whatsapp_catalog (
    code           text PRIMARY KEY CHECK (code <> ''),
    -- What Meta should have of it, and what it was given last. Empty when that is nothing.
    wanted         jsonb,
    given          jsonb,
    given_at       timestamptz,
    -- Meta's name for the package it went in, until Meta said what came of it.
    package        text,
    -- When somebody asked Meta to look at it again after it was rejected.
    asked_again_at timestamptz,
    -- The file of its picture, how that file looked, and the name the picture has for Meta.
    picture_file   text,
    picture_looks  text,
    picture        text
);
CREATE INDEX whatsapp_catalog_waits ON blank_core.whatsapp_catalog (code)
    WHERE wanted IS DISTINCT FROM given;
CREATE INDEX whatsapp_catalog_package ON blank_core.whatsapp_catalog (package)
    WHERE package IS NOT NULL;
CREATE INDEX whatsapp_catalog_picture ON blank_core.whatsapp_catalog (picture)
    WHERE picture IS NOT NULL;

REVOKE ALL ON TABLE blank_core.whatsapp_catalog FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_catalog FROM org;
