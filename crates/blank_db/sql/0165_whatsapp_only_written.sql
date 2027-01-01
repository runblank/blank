-- A line about the customer, such as a changed phone number or security code, is nothing that
-- they wrote, so nobody reads the chat because of it.
SET LOCAL ROLE org;

DROP TRIGGER came_in ON whatsapp.messages;
CREATE TRIGGER came_in AFTER INSERT OR UPDATE OF kind, chat ON whatsapp.messages
    FOR EACH ROW WHEN (NEW.from_customer AND NEW.kind NOT IN ('unsupported', 'group_news', 'system'))
    EXECUTE FUNCTION blank.whatsapp_came_in();

RESET ROLE;
