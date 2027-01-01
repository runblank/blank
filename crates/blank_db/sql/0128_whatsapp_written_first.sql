-- Finds whom the business wrote to first in the last day, which Meta limits.
SET LOCAL ROLE org;

CREATE INDEX messages_templates_newest ON whatsapp.messages (at)
    WHERE template IS NOT NULL AND NOT from_customer;

RESET ROLE;
