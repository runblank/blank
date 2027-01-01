-- WhatsApp's tables in words, for an agent: one line for each table the person may read,
-- with its columns and the words a column can hold. Only the ones named, when some are.
CREATE FUNCTION blank.whatsapp_tables(named text[] DEFAULT NULL) RETURNS text
LANGUAGE sql
STABLE
SET search_path = pg_catalog
AS $$
    SELECT string_agg('- `whatsapp.' || c.relname || '`: '
                      || coalesce(obj_description(c.oid, 'pg_class') || ' ', '') || has.columns,
                      E'\n' ORDER BY array_position(named, c.relname::text), c.relname)
      FROM pg_class c
     CROSS JOIN LATERAL (
           SELECT string_agg(a.attname || coalesce(' (' || can.hold || ')', ''), ', '
                             ORDER BY a.attnum) AS columns
             FROM pg_attribute a
            CROSS JOIN LATERAL (
                  SELECT string_agg(word[1], ', ') AS hold
                    FROM pg_constraint k
                   CROSS JOIN LATERAL regexp_matches(
                         pg_get_constraintdef(k.oid), '''([^'']+)''::text', 'g') AS word
                   WHERE k.conrelid = c.oid AND k.contype = 'c'
                     AND k.conkey = ARRAY[a.attnum]
                     AND pg_get_constraintdef(k.oid) ~ '= ANY \(+ARRAY\[') AS can
            WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped) AS has
     WHERE c.relnamespace = 'whatsapp'::regnamespace AND c.relkind IN ('r', 'p')
       AND has_table_privilege(c.oid, 'SELECT')
       AND (named IS NULL OR c.relname = ANY (named))
$$;

GRANT EXECUTE ON FUNCTION blank.whatsapp_tables(text[]) TO PUBLIC;
