# Doing something later

Everything you prepare can have a time. It waits on Today as usual and shows its time there.
Once the person approves it, it waits under Scheduled, and at its time Blank runs exactly
what was approved, by itself and without you.

Use it when the person names a later moment for the change itself: "raise my prices on
January 15", "at 5 today, close the old quotes", "when nobody works in it, tonight at 9".
A day that belongs in a record, such as the day of a visit, is a value and not a time.

## How

Give `at` to the tool that prepares it:

- `propose_rows` for rows, `propose_change` for the structure;
- `propose_file` for an Excel, Word or PDF file (the topic `files`);
- `whatsapp_do`, beside `with`, for a function of WhatsApp.

```json
{"at": "2027-01-15 09:00",
 "card": {"name": "Raise service prices by 5%",
          "plan": "Raises the price of all 38 services by 5%.",
          "table": {"columns": ["Service", "Now", "After"],
                    "rows": [["Gutter cleaning", "$180", "$189"],
                             ["Roof inspection", "$240", "$252"]],
                    "more": "36 more services"}},
 "changes": []}
```

- `at` is a day and a time in the workspace's time zone, which the first line of each
  request names. A time that has passed is refused.
- When the person gives a day and no time, take the start of their working day, and say in
  your answer which time you took. When they give no moment at all, leave `at` out.
- What you prepare now is what runs: the rows you read now and the values you work out now.
  A row added in the meantime is not in it. When that matters ("every quote that is open
  then"), say so in your answer.
- When somebody changes one of its rows or its file before that time, it does not run. It
  comes back to Today with the reason, and the person asks for it again. Blank looks after
  that by itself: you need no `expect` for it. Two actions that change the same value one
  after the other both run.
- The name on the card says what will happen, as the person would say it (the topic
  `cards`).
- Say in your answer when it will run, with the day, and that it waits on Today for a yes.

## What is scheduled

- `scheduled` reads what was approved: what runs now, what waits for its time and what ran
  lately, each with its number. What has a time and still waits for its yes is not in it:
  `today` has that, with its time. Asked what is going to happen, read both, and say which
  of it still needs a yes.
- `reschedule` moves one to another time, also one that still waits on Today for its yes.
  It needs no new yes. Do it only when the person asks.
- `withdraw` with its number cancels one.
- To change what one does, withdraw it and prepare the right one. It needs a new yes.
- One that ran is undone by the person, under Scheduled.

## What it is not

Each action runs once. There is nothing that repeats, no "every Monday" and no reminder: say
so in one sentence, and offer to prepare the next one. Nothing is decided at that time
either: an action cannot look first and then choose.
