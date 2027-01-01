# Sending to many people

Go through this in order:

- [ ] Find the list and the rows with `read`. Count them.
- [ ] Pick an active template. None fits: open `templates`, and say the campaign has to wait for Meta.
- [ ] `whatsapp_check` `save_campaign`. Read how many get it, who is left out and why, what it costs, how many days it takes.
- [ ] `whatsapp_do` `save_campaign`.
- [ ] `start_campaign`, with `at` when the owner named a time.
- [ ] Tell the person the number of people, the cost, and who is left out.

## Easy to get wrong

- No number named: use the one most of these people already write to, and say which it is.
- Use the owner's words for the audience. "Customers since October" is a filter on their list, not a guess at names. Filters work as on the screen: values to keep, or days from and to. Something they can't say, such as "people who bought twice", needs a column in the list first.
- Blank leaves out people who stopped offers, rows with no phone number, and US numbers for Marketing. Don't add them back.
- Meta counts people a day over all numbers together. Over the limit the rest goes out on the next days by itself. Don't split a campaign to get around it.
- `held` means Meta is watching how the first people react. It usually takes under an hour. Wait.
- `failed` is not one thing. Read `why` in `whatsapp.messages`, grouped. `send_rest` only reaches people Meta held back, after 24 hours, or the ones left when Meta paused the template, once it is active again.
- A campaign that is going out can't be stopped. Only one where Meta chooses can be paused, resumed or ended. A scheduled one can go back to drafts.
- A highest price lowers the cost and also how many people get it. Set one only when the owner asked.

## Example

"Send the new year offer to everyone whose last order was before October, tomorrow at ten":

1. `whatsapp_check` `save_campaign` `{"name": "New year kitchens", "template": "new_year_kitchen_offer", "from": "Sales", "audience": {"list": "Customers", "filters": {"last_order": {"to": "2026-09-30"}}}, "values": {"1": {"column": "first_name"}, "2": {"text": "15%"}, "3": {"text": "January 31"}}}`
2. The same with `whatsapp_do`, then `start_campaign` `{"campaign": "New year kitchens", "at": "2027-01-01 10:00"}`
