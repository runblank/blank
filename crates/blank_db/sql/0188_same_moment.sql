-- A moment is written with the workspace's own offset, so the same one reads differently
-- once the time zone of the workspace has changed. Taking a change back, and what a waiting
-- action stands on, compare the moment and not the way it is written.
CREATE FUNCTION blank.same_value(one jsonb, other jsonb) RETURNS boolean
LANGUAGE sql
STABLE
AS $$
    SELECT CASE
        WHEN one IS NOT DISTINCT FROM other THEN true
        WHEN jsonb_typeof(one) = 'string' AND jsonb_typeof(other) = 'string'
         AND one #>> '{}' ~ '^\d{4}-\d\d-\d\dT[\d:.]+[+-]\d\d:\d\d$'
         AND other #>> '{}' ~ '^\d{4}-\d\d-\d\dT[\d:.]+[+-]\d\d:\d\d$'
         AND pg_input_is_valid(one #>> '{}', 'timestamptz')
         AND pg_input_is_valid(other #>> '{}', 'timestamptz')
        THEN (one #>> '{}')::timestamptz = (other #>> '{}')::timestamptz
        ELSE false
    END
$$;

REVOKE ALL ON FUNCTION blank.same_value(jsonb, jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.same_value(jsonb, jsonb) TO PUBLIC;

DO $do$
DECLARE
    place text[];
    was   text;
    changed  text;
BEGIN
    FOREACH place SLICE 1 IN ARRAY ARRAY[
        ['blank.apply_changes(jsonb)',
         'before_row->e.key IS DISTINCT FROM e.value',
         'NOT blank.same_value(before_row->e.key, e.value)'],
        ['blank_core.stands_follow(bigint, jsonb, boolean)',
         'c.was->r.key = r.value',
         'c.was ? r.key AND blank.same_value(c.was->r.key, r.value)']
    ] LOOP
        was := pg_catalog.pg_get_functiondef(place[1]::regprocedure);
        changed := replace(was, place[2], place[3]);
        IF changed = was THEN
            RAISE EXCEPTION '% does not compare values as expected', place[1];
        END IF;
        EXECUTE changed;
    END LOOP;
END
$do$;
