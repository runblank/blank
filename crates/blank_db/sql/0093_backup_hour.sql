-- The hour the daily copy is made in the machine's time zone, as one row; NULL is
-- automatic.
CREATE TABLE blank_core.backup_hour (
    id   boolean PRIMARY KEY DEFAULT true CHECK (id),
    hour smallint CHECK (hour IS NULL OR (hour >= 0 AND hour <= 23))
);

INSERT INTO blank_core.backup_hour (id, hour) VALUES (true, NULL);

REVOKE ALL ON TABLE blank_core.backup_hour FROM PUBLIC;
