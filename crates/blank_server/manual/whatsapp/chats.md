# Writing to one person

1. Find the chat in `whatsapp.chats` by person or phone. Read the last messages, so you answer what was asked.
2. Look at `can_write_until`. In the future: `send_message`. Empty or past: ask `whatsapp_check` whether `send_message` works all the same, because Meta lets some numbers write without a template. That is for one person, never for an offer, and for text of up to 1,024 characters, alone or with buttons or a link. When the check says no: `send_template`.
3. For a template, pick an active one in `whatsapp.templates` that says what you mean, and fill its variables from the records. None fits: open `templates`.
4. Nobody to match, or two people with the same name: use the phone number from the record. Don't pick one of two.

## Choose the shape

Plain text is the default. Use buttons when they pick between 2 or 3 answers, a list for 4 to 10, a flow when you need several answers at once.

## Easy to get wrong

- A message from the customer opens the 24 hours. Yours doesn't.
- Stopped offers means no offers, also not as a reminder or in friendlier words. Tell the person you work for instead.
- A chat belongs to one number. Answer from that number unless the owner names another.
- No phone number in the chat means the person shows a username. You can still write. Ask for the number with `add: {"ask_for": "phone number"}` if a record needs it.
- `failed` has a reason in `why`. "May not be on WhatsApp" won't get better by sending again. "Held back by Meta" can go again with `send_again` after 24 hours. Any other needs a new message or a template.
- A changed security code needs a person's word. Don't confirm it yourself.

## When customers write

Blank does nothing by itself about a message that comes in. When the person says what should happen ("when somebody asks for the price list, send it", "on weekends say that we are back on Monday"), keep it in one function that an AI is given each time a customer writes:

```sql
CREATE OR REPLACE FUNCTION org.whatsapp_rules() RETURNS text
LANGUAGE sql STABLE AS $f$
    SELECT 'When somebody asks when we are open, say Monday to Saturday, 9 to 6.' || chr(10) ||
           'On Sundays say that we answer on Monday.'
$f$;
```

One plain sentence for each rule, in the workspace's own words. Read the function before you change it and keep the rules that are there. Say on the card that answers go out without anybody looking at them first. The AI that reads the message can look things up and do what reaches that one customer, such as answer, react or send a template. It changes no records and writes to nobody else, so a rule that asks for more won't work. To stop it, drop the function.

## Example

"Tell Ella the handles arrive on Tuesday." Ella wrote two hours ago:

`whatsapp_do` `send_message` `{"to": "Ella Moore", "text": "Hi Ella, the handles arrive on Tuesday. Shall we come on Wednesday?", "add": {"buttons": ["Wednesday is fine", "Another day"]}}`
