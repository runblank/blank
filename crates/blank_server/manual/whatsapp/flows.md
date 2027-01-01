# Making a flow

1. Read the list where the answers should go, and its columns. No list fits: make one first with `propose_change`.
2. `save_flow`. Give each question the column its answer goes into. A new column name adds the column.
3. Fix what the answer names and save again.
4. `publish_flow`. There is no review.
5. Send it with `send_message` and `add: {"flow": "..."}`, or put it on a template with an `open flow` button for people outside the 24 hours.

## Easy to get wrong

- Few questions. Two screens with one to three questions each get more answers than one long screen.
- Don't ask for what the records already have. Their name and phone number come by themselves, and fill the list's own columns for them.
- A column of the list that must be filled needs a question they have to answer. Without it no row is added, and the answers stay with the flow.
- All choices are fixed when it is published. Free times of the day can't be looked up live.
- Saving a published flow makes it a draft again. Publish it again, or it stops working for new people.
- To duplicate a flow, read its `screens` and save them under a new name.
- Never ask for a whole card, account or ID number.

## Example

`whatsapp_do` `save_flow` `{"name": "Service visit", "answers_go_to": "Jobs", "screens": [{"title": "The problem", "button": "Continue", "parts": [{"kind": "single choice", "ask": "What needs fixing?", "options": ["Tap", "Door or drawer", "Something else"], "must": true, "column": "Item"}]}, {"title": "Day", "button": "Send", "parts": [{"kind": "date picker", "ask": "Which day suits you?", "must": true, "column": "Day"}]}]}`
