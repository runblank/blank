-- The people who work in this workspace. The owner is kept in blank_core.owner, not here.
CREATE TABLE blank_core.people (
    login      text PRIMARY KEY CHECK (login <> '' AND login <> 'admin'),
    email      text NOT NULL CHECK (email = lower(email) AND email <> ''),
    account    text,
    name       text,
    invited_at timestamptz NOT NULL DEFAULT now(),
    joined_at  timestamptz,
    left_at    timestamptz
);

-- An account belongs to at most one of the workspace's people, all their days.
CREATE UNIQUE INDEX people_account_once ON blank_core.people (account)
    WHERE account IS NOT NULL;

-- An email belongs to at most one person who has not left.
CREATE UNIQUE INDEX people_email_once_here ON blank_core.people (email)
    WHERE left_at IS NULL;

REVOKE ALL ON TABLE blank_core.people FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.people FROM org;

-- Everybody in the workspace, for the admin to ask the AI about: the owner first, then
-- the others in the order they were invited.
CREATE FUNCTION blank.people()
RETURNS TABLE (login text, name text, email text, state text)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = blank_core, pg_temp
AS $$
    SELECT t.login, t.name, t.email, t.state
      FROM (
          SELECT 'admin'::text AS login, o.name, lower(o.email) AS email, 'owner'::text AS state,
                 0 AS place, timestamp 'epoch' AS invited_at, 'admin'::text AS tie
            FROM blank_core.owner o
           WHERE o.id
          UNION ALL
          SELECT p.login, p.name, p.email,
                 CASE
                     WHEN p.left_at IS NOT NULL THEN 'left'
                     WHEN p.joined_at IS NOT NULL THEN 'here'
                     ELSE 'invited'
                 END,
                 1, p.invited_at, p.login
            FROM blank_core.people p
      ) t
     ORDER BY t.place, t.invited_at, t.tie
$$;

REVOKE ALL ON FUNCTION blank.people() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.people() TO org;
