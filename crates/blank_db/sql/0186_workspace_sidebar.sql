-- The map of the workspace no longer gives the order of the sidebar with the lists: Blank
-- adds the sidebar to it, with its groups and its pages (see sidebar.rs).
DO $do$
BEGIN
    EXECUTE replace(pg_catalog.pg_get_functiondef('blank.workspace()'::regprocedure),
                    'Lists, in the order the top bar shows them', 'Lists');
END
$do$;
