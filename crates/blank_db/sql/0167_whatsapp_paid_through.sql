-- An order keeps the company its money goes through, also when its account is removed.
SET LOCAL ROLE org;

-- As Meta calls it, or upi.
ALTER TABLE whatsapp.payments ADD COLUMN company text;

CREATE FUNCTION whatsapp.payment_company() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.through IS NOT NULL THEN
        SELECT a.through INTO NEW.company
          FROM whatsapp.payment_accounts a WHERE a.name = NEW.through;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER company BEFORE INSERT OR UPDATE OF through ON whatsapp.payments
    FOR EACH ROW EXECUTE FUNCTION whatsapp.payment_company();
UPDATE whatsapp.payments SET through = through WHERE through IS NOT NULL;

-- An account that comes back under its name has its orders again, and Meta can be asked about
-- what was still open.
CREATE FUNCTION whatsapp.payment_account_back() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    UPDATE whatsapp.payments p
       SET through = NEW.name,
           ask_at = CASE WHEN p.state IN ('waiting', 'failed')
                           OR p.refunds @> '[{"state": "on its way"}]' THEN now()
                         ELSE p.ask_at END
     WHERE p.through IS NULL AND p.company = NEW.through AND p.content->>'through' = NEW.name;
    RETURN NULL;
END
$$;
CREATE TRIGGER account_back AFTER INSERT ON whatsapp.payment_accounts
    FOR EACH ROW EXECUTE FUNCTION whatsapp.payment_account_back();

RESET ROLE;
