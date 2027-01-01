-- When somebody went to Meta to ask for a review, so that nobody is told to do it again: of a
-- message in this chat that Meta read as an offer, or of what Meta holds back from the account.
SET LOCAL ROLE org;

ALTER TABLE whatsapp.chats ADD COLUMN review_asked_at timestamptz;
ALTER TABLE whatsapp.accounts ADD COLUMN review_asked_at timestamptz;

RESET ROLE;
