-- WhatsApp: everything in the schema whatsapp belongs to the workspace's owner, as the
-- schema org does, so the owner grants rights and makes row rules on it like on any list.
-- At first only the owner sees anything here.
CREATE SCHEMA whatsapp AUTHORIZATION org;

SET LOCAL ROLE org;
GRANT USAGE ON SCHEMA whatsapp TO PUBLIC;

CREATE TABLE whatsapp.numbers (
    -- What the team calls it. Everything that belongs to the number names it.
    name              text PRIMARY KEY CHECK (name <> ''),
    phone             text NOT NULL,
    -- Whether it is also used on a phone, and not only in Blank.
    on_phone          boolean NOT NULL DEFAULT false,
    state             text NOT NULL DEFAULT 'working'
                      CHECK (state IN ('working', 'disconnected', 'stopped', 'locked')),
    state_at          timestamptz NOT NULL DEFAULT now(),
    stopped_until     timestamptz,
    stopped_why       text,
    can_call          boolean NOT NULL DEFAULT false,
    blue_tick         boolean NOT NULL DEFAULT false,
    username          text,
    -- How many people can be written to first in a day, and how many of them are left now.
    -- Empty when Meta sets no limit.
    people_a_day      integer,
    people_left_today integer,
    catalog_link      text,
    -- What has to be fixed, in words.
    problem           text,

    -- Meta's own ids of the number and of the account it is in.
    meta_id           text UNIQUE,
    account_id        text,
    -- The name customers see, and how good Meta finds the messages.
    shown_name        text,
    quality           text CHECK (quality IN ('High', 'Medium', 'Low')),
    connected_at      timestamptz NOT NULL DEFAULT now(),
    -- How much of the old chats has come in, from 0 to 100. Empty when none are coming.
    history_percent   smallint CHECK (history_percent BETWEEN 0 AND 100),
    -- While Meta doesn't let the number call, and when it turned voicemail on by itself.
    calls_stopped_until timestamptz,
    calls_stopped_why   text,
    voicemail_forced_at timestamptz,
    -- What customers can open from a chat with this number.
    show_catalog      boolean NOT NULL DEFAULT false,
    show_cart         boolean NOT NULL DEFAULT false,
    -- Settings as Meta has them: the business profile, calls with their hours and days,
    -- ready questions and commands of a new chat, and the phone system without its password.
    profile           jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(profile) = 'object'),
    calls             jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(calls) = 'object'),
    new_chat          jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(new_chat) = 'object'),
    phone_system      jsonb CHECK (jsonb_typeof(phone_system) = 'object'),
    -- Whether messages wait when somebody's security code changes.
    hold_on_new_code  boolean NOT NULL DEFAULT false,
    blue_tick_asked_at timestamptz,
    pin_set_at        timestamptz,
    -- Where Meta keeps messages: a country, 'none', or empty when Meta decides.
    storage           text
);
COMMENT ON TABLE whatsapp.numbers IS 'One row for each connected number.';

-- A rule the owner adds here decides which numbers a person sees, and with them every
-- chat, message, call and campaign. Blank itself sees all of them.
ALTER TABLE whatsapp.numbers ENABLE ROW LEVEL SECURITY;
CREATE POLICY blank ON whatsapp.numbers TO blank_core USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, UPDATE, DELETE ON whatsapp.numbers TO blank_core;

RESET ROLE;
