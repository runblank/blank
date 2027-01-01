-- Meta takes an order number of up to 35 letters, digits, dots, dashes and underscores, and each
-- of them once. Owners write theirs as they like, such as 2027/1000, so what Meta knows an order
-- by is kept beside its number. Every one that Meta was ever given stays here.
CREATE TABLE blank_core.whatsapp_references (
    reference    text PRIMARY KEY CHECK (reference ~ '^[A-Za-z0-9_.-]{1,35}$'),
    order_number text NOT NULL
);
REVOKE ALL ON TABLE blank_core.whatsapp_references FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_references FROM org;

INSERT INTO blank_core.whatsapp_references (reference, order_number)
SELECT CASE WHEN n = 1 THEN p.order_number
            ELSE left(p.order_number, 34 - length(n::text)) || '-' || n
       END, p.order_number
  FROM whatsapp.payments p, generate_series(1, p.times) n
    ON CONFLICT DO NOTHING;

-- Finds one that nobody has yet, when an order is new and whenever it is asked for once more.
-- A dash stands for everything that Meta doesn't take. Of a long number the end stays, as that
-- is where numbers differ.
CREATE FUNCTION blank.whatsapp_reference() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    fits text := btrim(regexp_replace(NEW.order_number, '[^A-Za-z0-9_.-]+', '-', 'g'), '-');
    ending text := '';
    n integer := 1;
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.times = OLD.times THEN
        NEW.reference := OLD.reference;
        RETURN NEW;
    END IF;
    IF fits = '' THEN
        fits := 'order';
    END IF;
    LOOP
        NEW.reference := ltrim(right(fits, 35 - length(ending)), '-') || ending;
        INSERT INTO blank_core.whatsapp_references (reference, order_number)
        VALUES (NEW.reference, NEW.order_number)
            ON CONFLICT DO NOTHING;
        EXIT WHEN FOUND;
        n := n + 1;
        ending := '-' || n;
    END LOOP;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION blank.whatsapp_reference() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.whatsapp_reference() TO org;

SET LOCAL ROLE org;
ALTER TABLE whatsapp.payments
    ALTER COLUMN reference DROP EXPRESSION,
    ALTER COLUMN reference SET NOT NULL;
CREATE TRIGGER reference BEFORE INSERT OR UPDATE OF times, reference ON whatsapp.payments
    FOR EACH ROW EXECUTE FUNCTION blank.whatsapp_reference();
RESET ROLE;
