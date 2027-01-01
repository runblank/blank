-- Meta can stop the calls of a number in both directions, each until a time of its own.
-- calls_stopped_until is about the calls the number makes, this about the calls of customers.
SET LOCAL ROLE org;
ALTER TABLE whatsapp.numbers ADD COLUMN calls_in_stopped_until timestamptz;
RESET ROLE;
