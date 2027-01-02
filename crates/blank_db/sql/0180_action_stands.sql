-- What the rows that an action with a time changes held when it was prepared, as a list of
-- {"table": "jobs", "key": {"id": 3}, "row": {"starts_on": "2027-01-04"}}. When one of them
-- holds something else at its time, the action isn't carried out.
ALTER TABLE blank_core.proposals
    ADD COLUMN stands jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(stands) = 'array');

-- Reads what the rows that a list of changes touches hold now: the columns an update sets, and
-- the whole row for a delete. Left out are inserts, a change that says itself what it expects,
-- and rows that are not there before the list runs.
CREATE FUNCTION blank.rows_stand(changes jsonb) RETURNS jsonb
LANGUAGE plpgsql
AS $$
DECLARE
    change   jsonb;
    tbl      text;
    rel      regclass;
    pk_cols  text[];
    stored   text[];
    key_list text;
    held     jsonb;
    tables   text[] := '{}';
    keys     jsonb[] := '{}';
    rows     jsonb[] := '{}';
BEGIN
    FOR change IN SELECT value FROM jsonb_array_elements(changes) LOOP
        CONTINUE WHEN change->>'op' NOT IN ('update', 'delete') OR change ? 'expect'
            OR jsonb_typeof(change->'key') IS DISTINCT FROM 'object'
            OR EXISTS (SELECT 1 FROM jsonb_each(change->'key') AS k
                        WHERE jsonb_typeof(k.value) = 'object');
        tbl := change->>'table';
        SELECT c.oid::regclass INTO rel
          FROM pg_catalog.pg_class c
         WHERE c.relnamespace = 'org'::regnamespace AND c.relname = tbl AND c.relkind IN ('r', 'p');
        CONTINUE WHEN rel IS NULL;
        SELECT array_agg(a.attname::text ORDER BY k.ord),
               string_agg(format('%I', a.attname), ', ' ORDER BY k.ord)
          INTO pk_cols, key_list
          FROM pg_catalog.pg_index i
         CROSS JOIN LATERAL unnest(i.indkey::smallint[]) WITH ORDINALITY AS k(attnum, ord)
          JOIN pg_catalog.pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum
         WHERE i.indrelid = rel AND i.indisprimary;
        CONTINUE WHEN pk_cols IS NULL;
        -- Columns that hold a value of their own (not worked out from other columns).
        SELECT array_agg(a.attname::text) INTO stored
          FROM pg_catalog.pg_attribute a
         WHERE a.attrelid = rel AND a.attnum > 0 AND NOT a.attisdropped AND a.attgenerated = ''
           AND (change->>'op' = 'delete' OR change->'set' ? a.attname::text);
        CONTINUE WHEN stored IS NULL;
        EXECUTE format(
            'SELECT to_jsonb(t.*) FROM org.%1$I t WHERE (%2$s) = (SELECT %2$s FROM jsonb_populate_record(NULL::org.%1$I, $1))',
            tbl, key_list) USING change->'key' INTO held;
        CONTINUE WHEN held IS NULL;
        tables := tables || tbl;
        keys := keys || (SELECT jsonb_object_agg(c, held->c) FROM unnest(pk_cols) AS c);
        rows := rows || (SELECT jsonb_object_agg(c, held->c) FROM unnest(stored) AS c);
    END LOOP;
    RETURN (SELECT coalesce(jsonb_agg(jsonb_build_object('table', m.tbl, 'key', m.key, 'row', m.held)), '[]'::jsonb)
              FROM (SELECT u.tbl, u.key, jsonb_object_agg(e.key, e.value) AS held
                      FROM unnest(tables, keys, rows) AS u(tbl, key, held)
                     CROSS JOIN LATERAL jsonb_each(u.held) AS e
                     GROUP BY u.tbl, u.key) AS m);
END
$$;

-- Refuses when one of these rows holds something else now, or is gone.
CREATE FUNCTION blank.rows_still_stand(rows jsonb) RETURNS void
LANGUAGE plpgsql
AS $$
DECLARE
    item     jsonb;
    tbl      text;
    rel      regclass;
    key_list text;
    now_held jsonb;
    was_held jsonb;
BEGIN
    FOR item IN SELECT value FROM jsonb_array_elements(rows) LOOP
        tbl := item->>'table';
        SELECT c.oid::regclass INTO rel
          FROM pg_catalog.pg_class c
         WHERE c.relnamespace = 'org'::regnamespace AND c.relname = tbl AND c.relkind IN ('r', 'p');
        IF rel IS NULL THEN
            RAISE EXCEPTION 'there is no table "%" in org', tbl;
        END IF;
        SELECT string_agg(format('%I', k), ', ') INTO key_list
          FROM jsonb_object_keys(item->'key') AS k;
        -- What was held is written anew as the table writes it now, so that only a value can
        -- differ and never the way it is written.
        EXECUTE format(
            'SELECT to_jsonb(t.*), to_jsonb(jsonb_populate_record(NULL::org.%1$I, $2)) FROM org.%1$I t WHERE (%2$s) = (SELECT %2$s FROM jsonb_populate_record(NULL::org.%1$I, $1)) FOR UPDATE',
            tbl, key_list) USING item->'key', item->'row' INTO now_held, was_held;
        IF now_held IS NULL THEN
            RAISE EXCEPTION 'no row in "%" has the key %', tbl, item->'key';
        END IF;
        IF EXISTS (SELECT 1 FROM jsonb_object_keys(item->'row') AS c
                    WHERE now_held->c IS DISTINCT FROM was_held->c) THEN
            RAISE EXCEPTION 'the row % of "%" has changed since', item->'key', tbl;
        END IF;
    END LOOP;
END
$$;

REVOKE ALL ON FUNCTION blank.rows_stand(jsonb), blank.rows_still_stand(jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.rows_stand(jsonb), blank.rows_still_stand(jsonb) TO PUBLIC;

-- An action with a time changed rows, or was taken back. Another one that waits and was
-- prepared on the same values now starts from the new ones, so that both run.
CREATE FUNCTION blank_core.stands_follow(done bigint, undo_list jsonb, back boolean) RETURNS void
LANGUAGE sql
SET search_path = blank_core, pg_temp
AS $$
    WITH steps AS (
        SELECT u.value->>'table' AS tbl, u.value->'key' AS key, c.key AS col,
               c.value AS before, u.value->'expect'->c.key AS after, u.n
          FROM jsonb_array_elements(undo_list) WITH ORDINALITY AS u(value, n)
         CROSS JOIN LATERAL jsonb_each(u.value->'set') AS c
         WHERE u.value->>'op' = 'update'
    ), cells AS (
        -- A list undoes the last change first.
        SELECT tbl, key, col,
               (array_agg(before ORDER BY n DESC))[1] AS before,
               (array_agg(after ORDER BY n))[1] AS after
          FROM steps GROUP BY tbl, key, col
    ), changed AS (
        SELECT tbl, key,
               jsonb_object_agg(col, CASE WHEN back THEN after ELSE before END) AS was,
               jsonb_object_agg(col, CASE WHEN back THEN before ELSE after END) AS is_now
          FROM cells GROUP BY tbl, key
    ), moved AS (
        SELECT p.id,
               jsonb_agg(CASE WHEN c.tbl IS NULL THEN s.value ELSE jsonb_set(s.value, '{row}', (
                   SELECT jsonb_object_agg(r.key,
                              CASE WHEN c.was->r.key = r.value THEN c.is_now->r.key ELSE r.value END)
                     FROM jsonb_each(s.value->'row') AS r)) END ORDER BY s.n) AS stands
          FROM blank_core.proposals p
         CROSS JOIN LATERAL jsonb_array_elements(p.stands) WITH ORDINALITY AS s(value, n)
          LEFT JOIN changed c ON c.tbl = s.value->>'table' AND c.key = s.value->'key'
         WHERE p.status IN ('waiting', 'scheduled') AND p.run_at IS NOT NULL AND p.id <> done
         GROUP BY p.id
        HAVING bool_or(c.tbl IS NOT NULL)
    )
    UPDATE blank_core.proposals p SET stands = moved.stands
      FROM moved WHERE p.id = moved.id
$$;

REVOKE ALL ON FUNCTION blank_core.stands_follow(bigint, jsonb, boolean) FROM PUBLIC;

-- Approving an action with a time, and taking it back, is recorded as for any other row. It
-- stands on `scheduled` while it runs.
CREATE OR REPLACE FUNCTION blank.proposal_approved(proposal_id bigint, key uuid, undo_list jsonb) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
DECLARE
    who   text;
    timed boolean;
BEGIN
    SELECT p.token_actor, p.run_at IS NOT NULL INTO who, timed
      FROM blank_core.proposals p
     WHERE p.id = proposal_id AND p.token = key
       AND p.status = CASE WHEN p.run_at IS NULL THEN 'waiting' ELSE 'scheduled' END
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'proposal % cannot be marked as approved', proposal_id;
    END IF;
    IF undo_list IS NULL OR jsonb_typeof(undo_list) <> 'array' THEN
        RAISE EXCEPTION 'the undo list must be a list';
    END IF;

    UPDATE blank_core.proposals
       SET status = 'approved',
           decided_at = CASE WHEN timed THEN date_trunc('second', now()) ELSE now() END,
           undo = undo_list,
           error = NULL,
           token = NULL,
           token_actor = NULL
     WHERE id = proposal_id;

    INSERT INTO blank_core.audit_log (actor, action, subject)
    VALUES (coalesce(who, 'unknown'), 'proposal.approved', 'proposal:' || proposal_id);

    PERFORM blank_core.record_row_history(undo_list, 'ai', false);
    IF timed THEN
        PERFORM blank_core.stands_follow(proposal_id, undo_list, false);
    END IF;
END
$$;

CREATE OR REPLACE FUNCTION blank.proposal_undone(proposal_id bigint, key uuid) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
DECLARE
    who         text;
    stored_undo jsonb;
    timed       boolean;
BEGIN
    SELECT p.token_actor, p.undo, p.run_at IS NOT NULL INTO who, stored_undo, timed
      FROM blank_core.proposals p
     WHERE p.id = proposal_id AND p.status = 'approved' AND p.token = key
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'proposal % cannot be marked as undone', proposal_id;
    END IF;

    UPDATE blank_core.proposals
       SET status = 'waiting',
           decided_at = NULL,
           started_at = NULL,
           progress = NULL,
           undo = NULL,
           error = NULL,
           token = NULL,
           token_actor = NULL
     WHERE id = proposal_id;

    INSERT INTO blank_core.audit_log (actor, action, subject)
    VALUES (coalesce(who, 'unknown'), 'proposal.undone', 'proposal:' || proposal_id);

    PERFORM blank_core.record_row_history(stored_undo, 'undo', true);
    IF timed THEN
        PERFORM blank_core.stands_follow(proposal_id, stored_undo, true);
    END IF;
END
$$;
