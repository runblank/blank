-- A list's arrangement is returned only to a person who may read the list's relation.
CREATE OR REPLACE FUNCTION blank.list_look(list_id text) RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
    SELECT l.look
      FROM blank_core.list_looks l
      JOIN pg_catalog.pg_class c
        ON c.relnamespace = 'org'::regnamespace AND c.relname = l.list_id
     WHERE l.list_id = list_look.list_id
       AND c.relkind IN ('r', 'p', 'v', 'm')
       AND (pg_catalog.has_table_privilege(session_user, c.oid, 'SELECT')
            OR pg_catalog.has_any_column_privilege(session_user, c.oid, 'SELECT'))
$$;
