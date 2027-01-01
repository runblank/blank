-- What Meta counted by day, kept longer than Meta keeps it. A country is its code of two
-- letters, or empty where Meta doesn't tell it.
SET LOCAL ROLE org;

-- What calls cost is there too, with the category call and the number of calls.
--
-- How many of the free ones were free because an ad had brought the customer. They don't count
-- for the free replies of a month.
ALTER TABLE whatsapp.costs ADD COLUMN after_ad integer NOT NULL DEFAULT 0;

CREATE TABLE whatsapp.message_days (
    day       date NOT NULL,
    number    text NOT NULL REFERENCES whatsapp.numbers (name)
                  ON UPDATE CASCADE ON DELETE CASCADE,
    kind      text NOT NULL CHECK (kind IN ('template', 'reply', 'received')),
    country   text NOT NULL DEFAULT '',
    sent      integer NOT NULL DEFAULT 0,
    delivered integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, number, kind, country)
);
COMMENT ON TABLE whatsapp.message_days IS 'How many messages were sent and received, by day.';

CREATE TABLE whatsapp.call_days (
    day           date NOT NULL,
    number        text NOT NULL REFERENCES whatsapp.numbers (name)
                      ON UPDATE CASCADE ON DELETE CASCADE,
    from_customer boolean NOT NULL,
    country       text NOT NULL DEFAULT '',
    calls         integer NOT NULL DEFAULT 0,
    seconds       integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, number, from_customer, country)
);
COMMENT ON TABLE whatsapp.call_days IS 'How many calls there were, by day. What they cost is in costs.';

-- The last day of each number is where the next copy goes on.
CREATE INDEX costs_number ON whatsapp.costs (number, day);
CREATE INDEX message_days_number ON whatsapp.message_days (number, day);
CREATE INDEX call_days_number ON whatsapp.call_days (number, day);
-- What Meta hasn't counted yet is counted here.
CREATE INDEX messages_number ON whatsapp.messages (number, at);

ALTER TABLE whatsapp.message_days ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_their_numbers ON whatsapp.message_days
    USING (number IN (SELECT n.name FROM whatsapp.numbers n));
CREATE POLICY blank ON whatsapp.message_days TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.message_days TO blank_core;

ALTER TABLE whatsapp.call_days ENABLE ROW LEVEL SECURITY;
CREATE POLICY of_their_numbers ON whatsapp.call_days
    USING (number IN (SELECT n.name FROM whatsapp.numbers n));
CREATE POLICY blank ON whatsapp.call_days TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.call_days TO blank_core;

RESET ROLE;
