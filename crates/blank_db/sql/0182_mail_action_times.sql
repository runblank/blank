-- A suggestion made from email can have a time. Once one of its people says yes it is that
-- person's action: a row of theirs in `proposals` takes its place under the same number, and
-- the suggestion is off everybody's Today.
ALTER TABLE blank_core.mail_suggestions
    ADD COLUMN run_at timestamptz,
    -- What the rows it changes held when it was made, as in `proposals`.
    ADD COLUMN stands jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(stands) = 'array');

-- What a sheet remembers. The words of an email stay with the people who hold it, also when
-- one of them said yes to what was made from it.
CREATE OR REPLACE FUNCTION blank_core.memory_for(reader text, kind text, key text)
RETURNS TABLE (day text, source text, quote jsonb)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
    SELECT m.day, m.source, m.quote
      FROM (
          (
              SELECT DISTINCT ON (coalesce(p.fact_id, -p.id))
                     p.id, p.created_at,
                     to_char(p.created_at, CASE WHEN date_part('year', p.created_at) = date_part('year', current_date)
                                                THEN 'Mon FMDD' ELSE 'Mon FMDD, YYYY' END) AS day,
                     coalesce(p.card->>'source', '') AS source,
                     p.card->'quote' AS quote
                FROM blank_core.proposals p
               WHERE p.card->'about'->>'sheet' = kind
                 AND p.card->'about'->>'key' = key
                 AND CASE WHEN jsonb_typeof(p.card->'quote') = 'array'
                          THEN jsonb_array_length(p.card->'quote') > 0 ELSE false END
                 AND NOT EXISTS (SELECT 1 FROM blank_core.mail_suggestions s WHERE s.id = p.id)
               ORDER BY coalesce(p.fact_id, -p.id), p.id
          )
          UNION ALL
          (
              SELECT s.id, s.created_at,
                     to_char(s.created_at, CASE WHEN date_part('year', s.created_at) = date_part('year', current_date)
                                                THEN 'Mon FMDD' ELSE 'Mon FMDD, YYYY' END) AS day,
                     coalesce(s.card->>'source', '') AS source,
                     s.card->'quote' AS quote
                FROM blank_core.mail_suggestions s
               WHERE s.card->'about'->>'sheet' = kind
                 AND s.card->'about'->>'key' = key
                 AND CASE WHEN jsonb_typeof(s.card->'quote') = 'array'
                          THEN jsonb_array_length(s.card->'quote') > 0 ELSE false END
                 AND blank_core.mail_suggestion_visible(s.id, reader)
          )
      ) m
     ORDER BY m.created_at DESC, m.id DESC
     LIMIT 50
$$;
