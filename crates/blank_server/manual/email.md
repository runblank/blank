# Email

Each person who works here can connect their own mailbox, Gmail or Outlook, and read and
write email inside Blank. A mailbox is private to its person. You cannot read anybody's
email, and you cannot send one. What you do is give a workspace the parts that connect its
records with email, wherever they help this business. All of them work on any kind of record.

When an email comes in or goes out, and one of its addresses stands on a record, the
person's AI reads the thread by itself, in a reading of its own that is not part of this
conversation. When the email changes something, it puts one suggestion on Today, which
waits for a yes like everything else.

## An address on a record

This is what connects email with a workspace. Keep an address in a text column, show
it as a column of the list, and give it `"as": "email"` in the list's `"edit"` (the guide on
`editing`). A column that stands only on the sheet does not count: Blank would not know that
it holds an address, and email from there would belong to no record. One address in one cell.

Give an email column to every kind of record that stands for somebody the business writes
to, when it has none yet and the person wants to use email.

## The emails of a record

```json
{"title": "Roof repair",
 "emails": ["ann@example.com"]}
```

`"emails"` in what a sheet returns lists the addresses whose emails the record shows: its
own, or those of a record it belongs to, looked up in the sheet's function. Each person sees
only the emails from their own mailbox there. A person without any sees nothing, so it is
safe on every such sheet. In a `"layout"` its part is `{"part": "emails"}`. Leave empty
addresses out of the list.

## A send button

An action with `"email"` in place of `"act"` opens a new email. Nothing is sent until the
person presses Send there.

```json
"actions": [{"label": "Send email",
             "email": {"to": ["ann@example.com"]}}]
```

- `"to"`: the addresses it starts with. This is all a button needs.
- `"subject"` and `"text"`: only when the person asked for an email that is written already,
  such as a reminder with the amount and the day. Build the words in the sheet's function
  from the row, so that they are right each time.
- Leave the button out when the record has no address. In a page's `action` block it may have
  no `"to"` at all.

## What an email should change

Without any rules, the reading suggests what an email clearly says: a new date, a yes, a new
phone number. When the person says what should happen ("when a quote goes out, set it to
sent", "do not touch prices because of an email"), keep it in one function that the reading
is given each time:

```sql
CREATE OR REPLACE FUNCTION org.email_rules() RETURNS text
LANGUAGE sql STABLE AS $f$
    SELECT 'When a quote goes out, set its state to Sent.' || chr(10) ||
           'Never change a price because of an email.'
$f$;
```

One plain sentence for each rule, in the workspace's own words. Read the function before you
change it and keep the rules that are there. Something that must come out the same way every
time, with sums or several rows, belongs in a rule for a fact (the guide on `facts`): name
that fact in the sentence.

A person switches off for themselves whose emails the AI may read, on the record. You cannot
do that for them, and you cannot see it.
