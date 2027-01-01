-- When somebody means to send a draft. It doesn't go out by that: only whoever schedules it
-- gives it a time to go out at.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.campaigns ADD COLUMN planned_at timestamptz;

RESET ROLE;
