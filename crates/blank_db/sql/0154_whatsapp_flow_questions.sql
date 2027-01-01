-- What Blank has to know of a flow beside the form itself.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.flows
    -- The id of the list the answers go to, which stays when the list gets another name.
    ADD COLUMN list text,
    -- Everything customers may still be asked, also by a version before this one: by the name
    -- Meta gives an answer back under, {"ask", "kind", "column", "options"}.
    ADD COLUMN asked jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(asked) = 'object'),
    -- How it stands at Meta, in the words of `state`. Empty while Meta doesn't have it. A flow
    -- that is changed and not published again is a draft here and still out there.
    ADD COLUMN state_at_meta text,
    -- It was made elsewhere with more in it than Blank knows, so it can be sent and not changed.
    ADD COLUMN fixed boolean NOT NULL DEFAULT false;

RESET ROLE;
