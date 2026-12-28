-- A suggestion made from email may belong to several people at once. Every person on it
-- sees one row on their Today, and the first yes applies it. The rows are only reachable
-- through Blank's own functions and role, never by org or a person's login.

CREATE TABLE blank_core.mail_suggestions (
    id           bigint PRIMARY KEY,
    status       text NOT NULL DEFAULT 'waiting'
                 CHECK (status IN ('waiting', 'approved', 'failed', 'withdrawn')),
    card         jsonb NOT NULL CHECK (jsonb_typeof(card) = 'object'),
    changes      jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(changes) = 'array'),
    -- The emails it is based on, as fingerprints shared by everybody who got them.
    fingerprints text[] NOT NULL CHECK (cardinality(fingerprints) > 0),
    undo         jsonb,
    error        text,
    token        uuid,
    token_actor  text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    decided_at   timestamptz,
    withdrawn_at timestamptz
);
CREATE INDEX mail_suggestions_waiting ON blank_core.mail_suggestions (status, created_at DESC);
CREATE INDEX mail_suggestions_fingerprints ON blank_core.mail_suggestions USING gin (fingerprints);

-- Who the suggestion is for, and what each of them has said about it.
CREATE TABLE blank_core.mail_suggestion_people (
    suggestion_id bigint NOT NULL REFERENCES blank_core.mail_suggestions (id) ON DELETE CASCADE,
    person        text NOT NULL CHECK (person <> ''),
    declined_at   timestamptz,
    undone_at     timestamptz,
    PRIMARY KEY (suggestion_id, person)
);
CREATE INDEX mail_suggestion_people_person ON blank_core.mail_suggestion_people (person, suggestion_id);

-- Which emails of one person belong to each thread, for finding a thread's suggestion.
CREATE INDEX mail_messages_person_fingerprint ON blank_core.mail_messages (person, fingerprint);
CREATE INDEX mail_messages_person_thread ON blank_core.mail_messages (person, thread_id, time DESC, id DESC);

REVOKE ALL ON TABLE blank_core.mail_suggestions, blank_core.mail_suggestion_people FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.mail_suggestions, blank_core.mail_suggestion_people FROM org;

-- Whether the suggestion is still one this person may see: they are on it, have not said
-- no, are still in the workspace, and their own mailbox still holds every one of its
-- emails.
CREATE FUNCTION blank_core.mail_suggestion_visible(p_suggestion bigint, viewer text)
RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
    SELECT EXISTS (
        SELECT 1
          FROM blank_core.mail_suggestions s
          JOIN blank_core.mail_suggestion_people p
            ON p.suggestion_id = s.id AND p.person = viewer
         WHERE s.id = p_suggestion
           AND p.declined_at IS NULL
           AND (viewer = 'admin' OR EXISTS (
                   SELECT 1 FROM blank_core.people pe
                    WHERE pe.login = viewer AND pe.left_at IS NULL))
           AND NOT EXISTS (
                   SELECT 1 FROM unnest(s.fingerprints) AS f
                    WHERE NOT EXISTS (
                        SELECT 1 FROM blank_core.mail_messages m
                         WHERE m.person = viewer AND m.fingerprint = f))
    )
$$;

REVOKE ALL ON FUNCTION blank_core.mail_suggestion_visible(bigint, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank_core.mail_suggestion_visible(bigint, text) FROM org;

-- What was captured about one thing, for the person reading: the same words an ordinary
-- proposal keeps, and the words of the email suggestions this person is still on.
CREATE FUNCTION blank_core.memory_for(reader text, kind text, key text)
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

REVOKE ALL ON FUNCTION blank_core.memory_for(text, text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank_core.memory_for(text, text, text) FROM org;

-- Called as the last step of the transaction that applied a suggestion's changes on the
-- approver's connection, so the rows and their record are kept or dropped together.
CREATE FUNCTION blank.mail_suggestion_approved(p_suggestion bigint, key uuid, undo_list jsonb)
RETURNS void
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
DECLARE
    who text;
BEGIN
    SELECT s.token_actor INTO who
      FROM blank_core.mail_suggestions s
     WHERE s.id = p_suggestion AND s.status = 'waiting' AND s.token = key
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'mail suggestion % cannot be marked as approved', p_suggestion;
    END IF;
    IF undo_list IS NULL OR jsonb_typeof(undo_list) <> 'array' THEN
        RAISE EXCEPTION 'the undo list must be a list';
    END IF;

    UPDATE blank_core.mail_suggestions
       SET status = 'approved',
           decided_at = now(),
           undo = undo_list,
           error = NULL,
           token = NULL,
           token_actor = NULL
     WHERE id = p_suggestion;

    PERFORM blank_core.record_row_history(undo_list, 'ai', false);
END
$$;

REVOKE ALL ON FUNCTION blank.mail_suggestion_approved(bigint, uuid, jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.mail_suggestion_approved(bigint, uuid, jsonb) TO PUBLIC;

-- Called as the last step of the transaction that took an approved suggestion back. It
-- waits for a yes again, and the person who took it back has used their one taking back.
CREATE FUNCTION blank.mail_suggestion_undone(p_suggestion bigint, key uuid, p_person text)
RETURNS void
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
DECLARE
    who text;
    stored_undo jsonb;
BEGIN
    SELECT s.token_actor, s.undo INTO who, stored_undo
      FROM blank_core.mail_suggestions s
     WHERE s.id = p_suggestion AND s.status = 'approved' AND s.token = key
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'mail suggestion % cannot be marked as undone', p_suggestion;
    END IF;

    UPDATE blank_core.mail_suggestions
       SET status = 'waiting',
           decided_at = NULL,
           undo = NULL,
           error = NULL,
           token = NULL,
           token_actor = NULL
     WHERE id = p_suggestion;

    UPDATE blank_core.mail_suggestion_people
       SET undone_at = now()
     WHERE suggestion_id = p_suggestion AND person = p_person AND undone_at IS NULL;

    PERFORM blank_core.record_row_history(stored_undo, 'undo', true);
END
$$;

REVOKE ALL ON FUNCTION blank.mail_suggestion_undone(bigint, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.mail_suggestion_undone(bigint, uuid, text) TO PUBLIC;
