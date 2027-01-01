-- What Meta says beside the messages themselves.

-- The names in the phone book of a number's phone, by Meta's id of the number. A person
-- stands here by their phone number, by Meta's id of them, or once by each. The name is empty
-- once they were taken out of the phone book. Only Blank's own role reaches it.
CREATE TABLE blank_core.whatsapp_contacts (
    number     text NOT NULL,
    who        text NOT NULL,
    name       text,
    changed_at timestamptz NOT NULL,
    PRIMARY KEY (number, who)
);

-- The files that came in and still lie at Meta: of a message, or the picture of the ad that
-- brought somebody into a chat. One is taken out once the workspace has it, or when Meta
-- doesn't have it any more.
CREATE TABLE blank_core.whatsapp_files (
    place       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    message     text UNIQUE,
    chat        text UNIQUE,
    -- Meta's id of the file, or the address of the picture.
    at_meta     text NOT NULL,
    came_at     timestamptz NOT NULL DEFAULT now(),
    tries       integer NOT NULL DEFAULT 0,
    next_try_at timestamptz NOT NULL DEFAULT now(),
    error       text,
    CHECK (num_nonnulls(message, chat) = 1)
);
CREATE INDEX whatsapp_files_due ON blank_core.whatsapp_files (next_try_at, place);

REVOKE ALL ON TABLE blank_core.whatsapp_contacts, blank_core.whatsapp_files FROM PUBLIC;
REVOKE ALL ON TABLE blank_core.whatsapp_contacts, blank_core.whatsapp_files FROM org;

SET LOCAL ROLE org;

-- Stands for the customer's security code. Meta gives another one once the code changes.
ALTER TABLE whatsapp.chats ADD COLUMN code text;

-- What Meta counts a message as, such as marketing or service, once it says so.
ALTER TABLE whatsapp.messages ADD COLUMN counted_as text;

-- Replies to messages that haven't come yet name them by Meta's id.
CREATE INDEX messages_answers_later ON whatsapp.messages (answers)
    WHERE answers NOT LIKE 'm\_%';

RESET ROLE;
