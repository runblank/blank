-- Writes the group and the number of lists and pages into their comments, and leaves
-- everything else there as it is. Each move names a list by its view or a page by its id:
--   {"list": "quote_list", "group": "Money", "order": 12}, {"page": "crew_week", "order": 6}
-- "group": null takes it out of its group. What a move leaves out stays as it is. It runs
-- with the rights of whoever calls it, and Postgres lets only those write a comment who
-- have the rights of its owner.
CREATE OR REPLACE FUNCTION blank.arrange_sidebar(moves jsonb) RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
DECLARE
    move     jsonb;
    kind     text;
    what     text;
    doc      jsonb;
    settings jsonb;
BEGIN
    FOR move IN SELECT value FROM jsonb_array_elements(moves) LOOP
        kind := CASE WHEN move ? 'page' THEN 'page' ELSE 'list' END;
        IF kind = 'page' THEN
            SELECT 'FUNCTION ' || p.oid::regprocedure::text, obj_description(p.oid, 'pg_proc')::jsonb
              INTO what, doc
              FROM pg_proc p
             WHERE p.pronamespace = 'org'::regnamespace AND p.pronargs = 0
               AND p.proname::text = 'page_' || (move->>'page')
               AND blank.page_settings(obj_description(p.oid, 'pg_proc')) IS NOT NULL;
        ELSE
            SELECT CASE c.relkind WHEN 'v' THEN 'VIEW ' WHEN 'm' THEN 'MATERIALIZED VIEW '
                                  ELSE 'TABLE ' END || c.oid::regclass::text,
                   obj_description(c.oid, 'pg_class')::jsonb
              INTO what, doc
              FROM pg_class c
             WHERE c.relnamespace = 'org'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm')
               AND c.relname::text = move->>'list'
               AND blank.list_settings(obj_description(c.oid, 'pg_class')) IS NOT NULL;
        END IF;
        IF what IS NULL THEN
            RAISE EXCEPTION 'there is no % named "%"', kind, coalesce(move->>kind, '');
        END IF;
        settings := doc->kind;
        IF move ? 'group' THEN
            settings := settings - 'group';
            IF move->'group' <> 'null' THEN
                IF blank.sidebar_group(move) IS NULL THEN
                    RAISE EXCEPTION 'a group is a short name, up to 60 characters in one line';
                END IF;
                settings := settings || jsonb_build_object('group', blank.sidebar_group(move));
            END IF;
        END IF;
        IF move ? 'order' THEN
            settings := settings - 'order';
            IF move->'order' <> 'null' THEN
                IF blank.sidebar_order(move) IS NULL THEN
                    RAISE EXCEPTION 'the order of a list or a page is a number';
                END IF;
                settings := settings || jsonb_build_object('order', blank.sidebar_order(move));
            END IF;
        END IF;
        EXECUTE format('COMMENT ON %s IS %L', what, jsonb_set(doc, ARRAY[kind], settings));
    END LOOP;
END
$$;
