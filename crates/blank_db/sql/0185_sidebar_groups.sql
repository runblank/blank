-- The sidebar shows lists and pages under groups. A group is one more word in the comment
-- that already holds the name and the number of a list or a page:
--   COMMENT ON VIEW org.job_list IS '{"list": {"name": "Jobs", "order": 2, "group": "Work"}}';
-- Nothing else holds it: a group is there while something is in it.

-- The group that a list's or a page's settings name. NULL when they name none, and for
-- anything that is no short line of words.
CREATE FUNCTION blank.sidebar_group(settings jsonb) RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = pg_catalog
AS $$
    SELECT CASE WHEN jsonb_typeof(settings->'group') = 'string'
                 AND word.said ~ '^[^[:cntrl:]]{1,60}$'
                THEN word.said
           END
      FROM (SELECT regexp_replace(settings->>'group', '^\s+|\s+$', '', 'g') AS said) word
$$;

-- The number that a list's or a page's settings give it in the sidebar. NULL without one.
CREATE FUNCTION blank.sidebar_order(settings jsonb) RETURNS bigint
LANGUAGE sql
IMMUTABLE
SET search_path = pg_catalog
AS $$
    SELECT CASE WHEN jsonb_typeof(settings->'order') = 'number'
                THEN floor(least(greatest((settings->>'order')::numeric, -1e12), 1e12))::bigint
           END
$$;

-- Every list and page this person may see, without counting rows: the pages in their
-- order, then the lists in theirs. "movable" says whether this person may change the
-- comment, which Postgres lets only those do who have the rights of its owner.
CREATE FUNCTION blank.sidebar()
RETURNS TABLE (page boolean, id text, name text, in_group text, place bigint, movable boolean)
LANGUAGE sql
STABLE
SET search_path = pg_catalog
AS $$
    SELECT f.page, f.id, coalesce(nullif(f.settings->>'name', ''), f.id),
           blank.sidebar_group(f.settings), blank.sidebar_order(f.settings),
           pg_has_role(f.owner, 'USAGE')
      FROM (SELECT true AS page, substr(p.proname::text, 6) AS id, p.proowner AS owner,
                   blank.page_settings(obj_description(p.oid, 'pg_proc')) AS settings
              FROM pg_proc p
             WHERE p.pronamespace = 'org'::regnamespace
               AND p.proname::text ~ '^page_[a-z][a-z0-9_]{0,47}$'
               AND p.pronargs = 0
               AND has_function_privilege(p.oid, 'EXECUTE')
            UNION ALL
            SELECT false, c.relname::text, c.relowner,
                   blank.list_settings(obj_description(c.oid, 'pg_class'))
              FROM pg_class c
             WHERE c.relnamespace = 'org'::regnamespace
               AND c.relkind IN ('r', 'p', 'v', 'm')
               AND (has_table_privilege(c.oid, 'SELECT')
                    OR has_any_column_privilege(c.oid, 'SELECT'))) f
     WHERE f.settings IS NOT NULL
     ORDER BY f.page DESC,
              CASE WHEN jsonb_typeof(f.settings->'order') = 'number'
                   THEN (f.settings->'order')::numeric END NULLS LAST,
              f.id
$$;

-- Writes the group and the number of lists and pages into their comments, and leaves
-- everything else there as it is. Each move is {"page", "id", "group", "order"}. It runs
-- with the rights of whoever calls it.
CREATE FUNCTION blank.arrange_sidebar(moves jsonb) RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
DECLARE
    r    record;
    kind text;
BEGIN
    FOR r IN
        SELECT m.page, m."group", m."order", t.what, t.said::jsonb AS doc
          FROM jsonb_to_recordset(moves)
               AS m(page boolean, id text, "group" text, "order" bigint)
          JOIN LATERAL (
                SELECT 'FUNCTION ' || p.oid::regprocedure::text AS what,
                       obj_description(p.oid, 'pg_proc') AS said
                  FROM pg_proc p
                 WHERE m.page AND p.pronamespace = 'org'::regnamespace
                   AND p.proname::text = 'page_' || m.id AND p.pronargs = 0
                UNION ALL
                SELECT CASE c.relkind WHEN 'v' THEN 'VIEW ' WHEN 'm' THEN 'MATERIALIZED VIEW '
                                      ELSE 'TABLE ' END || c.oid::regclass::text,
                       obj_description(c.oid, 'pg_class')
                  FROM pg_class c
                 WHERE NOT m.page AND c.relnamespace = 'org'::regnamespace
                   AND c.relname::text = m.id AND c.relkind IN ('r', 'p', 'v', 'm')) t ON true
    LOOP
        kind := CASE WHEN r.page THEN 'page' ELSE 'list' END;
        EXECUTE format('COMMENT ON %s IS %L', r.what, jsonb_set(r.doc, ARRAY[kind],
            (r.doc->kind) - 'group' - 'order'
            || jsonb_strip_nulls(jsonb_build_object('group', r."group", 'order', r."order"))));
    END LOOP;
END
$$;

REVOKE ALL ON FUNCTION blank.sidebar_group(jsonb) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank.sidebar_order(jsonb) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank.sidebar() FROM PUBLIC;
REVOKE ALL ON FUNCTION blank.arrange_sidebar(jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.sidebar_group(jsonb) TO org;
GRANT EXECUTE ON FUNCTION blank.sidebar_order(jsonb) TO org;
GRANT EXECUTE ON FUNCTION blank.sidebar() TO org;
GRANT EXECUTE ON FUNCTION blank.arrange_sidebar(jsonb) TO org;
