-- A template that Meta has never seen can still get another name or language. The drafts of
-- campaigns that use it go on using it.
SET LOCAL ROLE org;

CREATE FUNCTION whatsapp.campaigns_follow() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.campaigns c
       SET template = NEW.name, language = NEW.language
     WHERE c.template = OLD.name AND c.language = OLD.language AND c.state = 'draft';
    RETURN NULL;
END
$$;
CREATE TRIGGER campaigns_follow AFTER UPDATE OF name, language ON whatsapp.templates
    FOR EACH ROW WHEN ((OLD.name, OLD.language) IS DISTINCT FROM (NEW.name, NEW.language))
    EXECUTE FUNCTION whatsapp.campaigns_follow();

RESET ROLE;
