# Calls

You can't talk on a call. You can get everything ready for the person who does.

- **"Call Ella."** Look at `may_call_until` in `whatsapp.chats`. In the future: `ask_person` with `call somebody`, so the button waits for the person. Empty: `ask_to_call` first. Somebody can call once they have said yes.
- **"Who called?"** Read `whatsapp.calls` where nobody answered. `voicemail` has the words they left. Answer in the chat: a missed call opens the 24 hours.
- **"We're closed on the 14th."** `set_calls` with `special_days`. It adds to the days that are there.

## Easy to get wrong

- Calls ring in Blank only for a number that is not on a phone too, and only once Meta has verified the business. `can_call` in `whatsapp.numbers` says so.
- One request to call a day and two a week for each person. After 4 calls in a row they didn't answer, Meta takes the permission back.
- Customers calling the business is free. Meta charges for the minutes of a call that the business makes.
- Recording needs a reason, and both people hear it before the call is recorded.

## Example

`whatsapp_do` `set_calls` `{"number": "Service", "special_days": [{"day": "2027-01-14", "hours": []}, {"day": "2027-01-15", "hours": [["10:00", "13:00"]]}]}`
