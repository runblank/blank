-- How often a flow went out, as its own message or behind the button of a template.
SET LOCAL ROLE org;

CREATE FUNCTION whatsapp.flow_went_out() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    gone text[] := ARRAY['accepted', 'held', 'delivered', 'read'];
BEGIN
    UPDATE whatsapp.flows f
       SET sent = greatest(0, f.sent + (NEW.state = ANY (gone))::int - (OLD.state = ANY (gone))::int)
     WHERE f.name = CASE NEW.kind
               WHEN 'flow' THEN NEW.content->>'flow'
               ELSE (SELECT b->>'value' FROM jsonb_path_query(NEW.content, '$.buttons[*]') b
                      WHERE b->>'kind' = 'open flow' LIMIT 1)
           END;
    RETURN NULL;
END
$$;
-- At the very end of a change, so that nothing waits for the other messages of a campaign.
CREATE CONSTRAINT TRIGGER flow_went_out AFTER UPDATE ON whatsapp.messages
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW WHEN (
        NEW.kind IN ('flow', 'template')
        AND OLD.state IN ('accepted', 'held', 'delivered', 'read')
            IS DISTINCT FROM NEW.state IN ('accepted', 'held', 'delivered', 'read'))
    EXECUTE FUNCTION whatsapp.flow_went_out();

RESET ROLE;
