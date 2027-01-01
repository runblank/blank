-- What Meta decided about a number, and how the account stands with paying and with writing
-- to people without a template.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.numbers
    -- When it got the blue tick, and when Meta last said no.
    ADD COLUMN blue_tick_at          timestamptz,
    ADD COLUMN blue_tick_refused_at  timestamptz,
    -- Names Meta keeps free for it, the last change that counted, and until when Meta takes
    -- no other one.
    ADD COLUMN username_reserved     text[] NOT NULL DEFAULT '{}',
    ADD COLUMN username_changed_at   timestamptz,
    ADD COLUMN username_locked_until timestamptz;

ALTER TABLE whatsapp.accounts
    -- Since when Meta has nothing to charge, or couldn't charge what it has.
    ADD COLUMN no_card_at     timestamptz,
    ADD COLUMN card_failed_at timestamptz,
    -- What Meta says is wrong, in its own words.
    ADD COLUMN problem        text,
    -- Meta lets some accounts write without a template after the 24 hours. When it last said
    -- something about that, when it warned, and until when it doesn't allow it: 'infinity'
    -- when it never will again.
    ADD COLUMN without_template_told_at       timestamptz,
    ADD COLUMN without_template_warned_at     timestamptz,
    ADD COLUMN without_template_stopped_until timestamptz;

-- The template Meta made of a message that was written without one, by Meta's id.
ALTER TABLE whatsapp.messages ADD COLUMN made_template text;
CREATE INDEX messages_made_template ON whatsapp.messages (made_template)
    WHERE made_template IS NOT NULL;

RESET ROLE;
