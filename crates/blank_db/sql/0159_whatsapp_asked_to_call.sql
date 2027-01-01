-- Meta lets the business ask somebody once a day and twice a week whether it may call them,
-- and counts from the start again once a call was taken. And what they answered counts as they
-- said it last, however late Meta tells it.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.chats
    ADD COLUMN asked_to_call_before timestamptz,
    ADD COLUMN call_answer_at timestamptz;

CREATE FUNCTION whatsapp.call_taken() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.chats c
       SET asked_to_call_before =
               CASE WHEN c.asked_to_call_before > NEW.started_at THEN c.asked_to_call_before END,
           asked_to_call_at =
               CASE WHEN c.asked_to_call_at > NEW.started_at THEN c.asked_to_call_at END
     WHERE c.id = NEW.chat AND c.asked_to_call_at IS NOT NULL;
    RETURN NULL;
END
$$;

CREATE TRIGGER call_begun_taken AFTER INSERT ON whatsapp.calls
    FOR EACH ROW WHEN (NEW.answered) EXECUTE FUNCTION whatsapp.call_taken();
CREATE TRIGGER call_taken AFTER UPDATE OF answered ON whatsapp.calls
    FOR EACH ROW WHEN (NEW.answered AND NOT OLD.answered) EXECUTE FUNCTION whatsapp.call_taken();

RESET ROLE;
