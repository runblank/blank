# Making a template

1. Read `whatsapp.templates`. An active one that says the same is the best answer.
2. `find_ready_template` in Meta's library. Used unchanged, it needs no review.
3. Otherwise `save_template`. Fix every mistake it names, save again, until the list is empty.
4. `submit_template` when the owner asked for the template to be used. Say that Meta usually answers within 24 hours.

## What Meta approves

- The category must match. A reminder with "and 10% off" in it is Marketing.
- Words before the first variable and after the last one. At most one empty line between paragraphs.
- Say what it is about: "Hi {{1}}, your visit is on {{2}}" passes. "Hi {{1}}, there is news about {{2}}" gets rejected, because nobody can tell what it is.
- Samples that look real: a name, a date, an amount with its sign. No customer's real details.
- Never ask for a whole card, account or ID number.

## Easy to get wrong

- An active template can be edited once in 24 hours and 10 times in 30 days, and every edit is reviewed again. To try another wording, duplicate it.
- Paused means people reported it or didn't read it. Waiting brings it back, a better text keeps it. The third time Meta disables it for good.
- Meta can move a Utility template to Marketing. `moves_on` says when. From then on each message costs more and some people don't get it.
- A new Marketing template needs about 10 minutes after approval before the first message.

## Example

"We need a reminder for visits":

`whatsapp_do` `save_template` `{"name": "visit_reminder", "language": "English", "category": "Utility", "text": "Hi {{1}}, we're coming on {{2}} at {{3}} to measure your kitchen. Does that still suit you?", "samples": {"1": "Ella", "2": "January 5", "3": "10:30 am"}, "parts": {"buttons": [{"kind": "reply", "text": "Yes"}, {"kind": "reply", "text": "Another day"}]}}`
