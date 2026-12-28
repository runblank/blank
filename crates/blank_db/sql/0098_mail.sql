-- Each person's own copy of their mailbox: the account, its threads, emails and
-- attachment details. Only Blank's own role reaches these tables; neither org nor any
-- person's login has rights on them.

CREATE TABLE blank_core.mail_accounts (
    -- The login of the person whose mailbox this is.
    person       text PRIMARY KEY CHECK (person <> ''),
    kind         text NOT NULL CHECK (kind IN ('gmail', 'outlook')),
    address      text NOT NULL CHECK (address <> ''),
    -- Where the provider's next fetch goes on from, as the provider names it.
    place        jsonb NOT NULL DEFAULT '{}'::jsonb,
    -- Counts passes over the mailbox; a full pass after a place is too old gets a new one.
    pass         bigint NOT NULL DEFAULT 1,
    -- Whether a full pass is under way to find mail the new pass no longer sees.
    resync       boolean NOT NULL DEFAULT false,
    -- When the person last connected the mailbox.
    connected_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE blank_core.mail_threads (
    id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    person             text NOT NULL REFERENCES blank_core.mail_accounts (person) ON DELETE CASCADE,
    -- The provider's own id for this conversation.
    provider_thread_id text NOT NULL,
    subject            text NOT NULL DEFAULT '',
    -- The people on the thread: [{"name": "Ann", "address": "ann@example.com"}].
    people             jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(people) = 'array'),
    -- The first words of the newest email.
    preview            text NOT NULL DEFAULT '',
    -- The newest email overall, and the newest one in each folder Blank lists.
    newest_at          timestamptz NOT NULL,
    inbox_at           timestamptz,
    sent_at            timestamptz,
    archive_at         timestamptz,
    unread             boolean NOT NULL DEFAULT false,
    message_count      integer NOT NULL DEFAULT 0 CHECK (message_count >= 0),
    has_attachments    boolean NOT NULL DEFAULT false,
    UNIQUE (person, provider_thread_id)
);

-- The inbox, sent and archive pages read this order, one person at a time.
CREATE INDEX mail_threads_inbox ON blank_core.mail_threads (person, inbox_at DESC)
    WHERE inbox_at IS NOT NULL;
CREATE INDEX mail_threads_sent ON blank_core.mail_threads (person, sent_at DESC)
    WHERE sent_at IS NOT NULL;
CREATE INDEX mail_threads_archive ON blank_core.mail_threads (person, archive_at DESC)
    WHERE archive_at IS NOT NULL;
CREATE INDEX mail_threads_newest ON blank_core.mail_threads (person, newest_at DESC);

-- Every address of an email in small letters, from its sender and recipients.
CREATE FUNCTION blank_core.mail_message_addresses(
    from_address text, to_people jsonb, cc_people jsonb, bcc_people jsonb)
RETURNS text[] LANGUAGE sql IMMUTABLE SET search_path = pg_catalog
AS $$
    SELECT coalesce(
               array_agg(DISTINCT lower(party.address) ORDER BY lower(party.address)),
               '{}'::text[])
      FROM (
          SELECT from_address AS address
          UNION ALL SELECT p->>'address' FROM jsonb_array_elements(to_people) AS p
          UNION ALL SELECT p->>'address' FROM jsonb_array_elements(cc_people) AS p
          UNION ALL SELECT p->>'address' FROM jsonb_array_elements(bcc_people) AS p
      ) AS party
     WHERE party.address IS NOT NULL AND party.address <> ''
$$;

-- The words of the names, addresses, subject and text, for the simple text search. Only
-- the first part of a long text is searched, so the value stays under Postgres's limit.
CREATE FUNCTION blank_core.mail_message_search(
    subject text, body text, from_name text, from_address text,
    to_people jsonb, cc_people jsonb, bcc_people jsonb)
RETURNS tsvector LANGUAGE sql IMMUTABLE SET search_path = pg_catalog
AS $$
    SELECT to_tsvector('simple',
        left(coalesce(subject, ''), 10000) || ' '
        || left(coalesce(body, ''), 100000) || ' '
        || left(coalesce(from_name, ''), 2000) || ' '
        || left(coalesce(from_address, ''), 2000) || ' '
        || left(coalesce((SELECT string_agg(coalesce(p->>'name', '') || ' ' || coalesce(p->>'address', ''), ' ' ORDER BY n)
                       FROM jsonb_array_elements(to_people) WITH ORDINALITY AS e(p, n)), ''), 10000) || ' '
        || left(coalesce((SELECT string_agg(coalesce(p->>'name', '') || ' ' || coalesce(p->>'address', ''), ' ' ORDER BY n)
                       FROM jsonb_array_elements(cc_people) WITH ORDINALITY AS e(p, n)), ''), 10000) || ' '
        || left(coalesce((SELECT string_agg(coalesce(p->>'name', '') || ' ' || coalesce(p->>'address', ''), ' ' ORDER BY n)
                       FROM jsonb_array_elements(bcc_people) WITH ORDINALITY AS e(p, n)), ''), 10000))
$$;

CREATE TABLE blank_core.mail_messages (
    id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    person             text NOT NULL REFERENCES blank_core.mail_accounts (person) ON DELETE CASCADE,
    thread_id          bigint NOT NULL REFERENCES blank_core.mail_threads (id) ON DELETE CASCADE,
    -- The provider's own ids for this email and its conversation there.
    provider_id        text NOT NULL,
    provider_thread_id text NOT NULL,
    -- The Message-ID, In-Reply-To and References headers, each id in angle brackets.
    message_id         text,
    in_reply_to        text,
    references_header  text,
    folder             text NOT NULL CHECK (folder IN ('inbox', 'sent', 'archive')),
    from_name          text,
    from_address       text NOT NULL CHECK (from_address = lower(from_address)),
    to_people          jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(to_people) = 'array'),
    cc_people          jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(cc_people) = 'array'),
    bcc_people         jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(bcc_people) = 'array'),
    subject            text NOT NULL DEFAULT '',
    text               text NOT NULL DEFAULT '',
    time               timestamptz NOT NULL,
    read               boolean NOT NULL DEFAULT false,
    -- The same for two people who got the same email: a hash of its Message-ID,
    -- sender, subject and time.
    fingerprint        text NOT NULL,
    -- The pass over the mailbox that last saw this email.
    seen_pass          bigint NOT NULL DEFAULT 1,
    addresses          text[] GENERATED ALWAYS AS (
        blank_core.mail_message_addresses(from_address, to_people, cc_people, bcc_people)
    ) STORED,
    -- Asked with search @@ plainto_tsquery('simple', $word) or a prefix query.
    search             tsvector GENERATED ALWAYS AS (
        blank_core.mail_message_search(subject, text, from_name, from_address,
                                       to_people, cc_people, bcc_people)
    ) STORED,
    UNIQUE (person, provider_id)
);

-- The folder pages of one person, and one thread's emails in order.
CREATE INDEX mail_messages_inbox ON blank_core.mail_messages (person, time DESC)
    WHERE folder = 'inbox';
CREATE INDEX mail_messages_sent ON blank_core.mail_messages (person, time DESC)
    WHERE folder = 'sent';
CREATE INDEX mail_messages_thread ON blank_core.mail_messages (thread_id, time);
-- Finding the emails a full pass no longer saw.
CREATE INDEX mail_messages_seen_pass ON blank_core.mail_messages (person, seen_pass);
-- Asking which emails of one person are with an address, and searching their words.
CREATE INDEX mail_messages_addresses ON blank_core.mail_messages USING gin (addresses);
CREATE INDEX mail_messages_search ON blank_core.mail_messages USING gin (search);

CREATE TABLE blank_core.mail_attachments (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    message_id bigint NOT NULL REFERENCES blank_core.mail_messages (id) ON DELETE CASCADE,
    name       text NOT NULL DEFAULT '',
    mime_type  text NOT NULL DEFAULT '',
    size       bigint NOT NULL CHECK (size >= 0),
    -- What the provider needs to fetch the attachment, as it names it. The bytes are
    -- fetched then and never kept.
    provider   jsonb NOT NULL DEFAULT '{}'::jsonb
);
CREATE INDEX mail_attachments_message ON blank_core.mail_attachments (message_id);

REVOKE ALL ON TABLE blank_core.mail_accounts, blank_core.mail_threads,
    blank_core.mail_messages, blank_core.mail_attachments FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.mail_accounts, blank_core.mail_threads,
    blank_core.mail_messages, blank_core.mail_attachments FROM org;
REVOKE ALL ON FUNCTION blank_core.mail_message_addresses(text, jsonb, jsonb, jsonb) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank_core.mail_message_search(text, text, text, text, jsonb, jsonb, jsonb) FROM PUBLIC;
