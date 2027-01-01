-- How WhatsApp's tables stand in this transaction: which there are, with their columns, and
-- how many rows were written. Two answers that differ mean that something in between wrote
-- there or changed a table. Who may see them is not part of it.
CREATE FUNCTION blank.whatsapp_stands() RETURNS text
LANGUAGE sql
SET search_path = pg_catalog
AS $$
    SELECT md5(string_agg(
               concat_ws(':', c.oid, c.relname,
                         -- Emptying a table gives it a new file and counts no rows.
                         c.relfilenode,
                         pg_stat_get_xact_tuples_inserted(c.oid)
                         + pg_stat_get_xact_tuples_updated(c.oid)
                         + pg_stat_get_xact_tuples_deleted(c.oid),
                         (SELECT string_agg(concat_ws(' ', a.attname, a.atttypid, a.attnotnull),
                                            ',' ORDER BY a.attnum)
                            FROM pg_attribute a
                           WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped)),
               E'\n' ORDER BY c.oid))
      FROM pg_class c
     WHERE c.relnamespace = 'whatsapp'::regnamespace AND c.relkind IN ('r', 'p')
$$;

GRANT EXECUTE ON FUNCTION blank.whatsapp_stands() TO PUBLIC;
