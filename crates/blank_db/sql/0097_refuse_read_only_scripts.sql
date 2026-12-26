-- A transaction that only reads cannot run a script: several statements in one question
-- could otherwise take locks or change session settings. Trials and approved changes run
-- in transactions that may write.
CREATE OR REPLACE FUNCTION blank.run(script text) RETURNS void
LANGUAGE plpgsql
AS $$
BEGIN
    IF current_user = 'blank_core' THEN
        RAISE EXCEPTION 'blank.run is not for Blank''s own role';
    END IF;
    IF pg_catalog.current_setting('transaction_read_only') = 'on' THEN
        RAISE EXCEPTION 'blank.run only runs in a transaction that may change the workspace';
    END IF;
    EXECUTE script;
END
$$;
