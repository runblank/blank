# Cards

A card is what a row on Today says. It is a JSON object. Write it for a person who does
not know that there is a database.

```json
{"name": "Crestline Roof",
 "about": {"sheet": "customer", "key": "12"},
 "meta": "Quote signed",
 "plan": "Open a job that starts Jan 4 and send the deposit invoice.",
 "done": "Job opened and invoice sent.",
 "amount": "$6,500",
 "source": "You typed",
 "quote": [{"text": "Crestline signed, ", "marked": false},
           {"text": "we start on the 4th", "marked": true}],
 "facts": [{"label": "Starts", "value": "Jan 4"}],
 "lines": [{"name": "Deposit invoice", "detail": "Due Jan 11", "amount": "$1,950"}],
 "more": "2 more"}
```

## Always

- `"name"`: who or what the row is about, as the person names it: a customer, a job.
  For a change to the workspace itself, name what it adds: "Suppliers list". With a time
  (the topic `scheduling`) it says what will happen, as the person would say it: "Raise
  service prices by 5%".
- `"plan"`: what approving will do, in one or two sentences that start with a verb.

## When they help

- `"about"`: the sheet that says more, as `{"sheet": kind, "key": text}`. The thing's
  sheet then remembers the row's words.
- `"meta"`: a few words beside the name that say what happened: "Quote signed", "You
  asked". Blank adds the time after them.
- `"done"`: the sentence shown in place of the plan once the row is approved.
- `"amount"`: one figure, written to be read: "$6,500".
- `"count"`: how many things one approval covers, when it is more than one.
- `"look"`: true marks a row a person should look at closely before approving: an
  amount that does not match, something you had to assume. Say why in the plan.
- `"source"` and `"quote"`: where this came from, and its exact words. The quote is a
  list of pieces, and `"marked": true` marks the words a value was read from.
- `"facts"`: labels and values read from the source. The card of a new list or page that
  stands under a group says which: `{"label": "Group", "value": "Work"}`.
- `"lines"`: what a batch covers, one line each. `"more"` is a closing line under them.
- `"table"`: what changes, as a small table: `{"columns": ["Service", "Now", "After"],
  "rows": [["Gutter cleaning", "$180", "$189"]], "more": "33 more services"}`. Give one to
  everything with a time, because the person opens it again later. At most about 8 rows;
  `"more"` says what is left out.
- `"tour"`: only on a new workspace's card; the topic `start` says how.

Write every value ready to read: "Jan 4", "$6,500". Use sentence case and the person's
own words. No table names, no column names, no ids.
