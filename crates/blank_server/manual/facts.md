# Facts and rules

A fact is something that happened, read from what a person typed or from what came in:
a quote was signed, a payment arrived. A rule is the workspace's own function that says
what to prepare when a fact of one kind arrives. Rules make the business act the same
way every time, so record a fact whenever a rule exists for what happened, and prepare
rows by hand only when none does.

The map lists the kinds under "Facts the workspace handles". Read a rule before you use
it, to see which values it reads: `workspace` with `show` set to `on_<kind>`.

## Recording a fact

```json
{"kind": "payment_received",
 "data": {"invoice": 1041, "paid_on": "2027-01-04"},
 "source": "You typed",
 "quote": "Northstar paid 1041 this morning"}
```

- `"kind"`: lowercase letters, digits and underscores, starting with a letter.
- `"data"`: the values the rule reads. Numbers as numbers, days as `YYYY-MM-DD` text.
- `"source"`: where it came from, in words a person reads. `"quote"`: the exact words
  it was read from. Both are shown when the person opens the row.
- The answer says how many rows the rule prepared on Today. A kind without a rule
  prepares nothing.

## Writing a rule

```sql
org.on_<kind>(fact jsonb) RETURNS SETOF jsonb
```

It returns one JSON object for each row it wants on Today:

```json
{"card": {"name": "Invoice 1041", "plan": "Mark the invoice as paid."},
 "changes": [{"op": "update", "table": "invoices", "key": {"id": 7},
              "set": {"status": "Paid"}}],
 "held": false}
```

- `"card"`: what the row says (the guide on `cards`). It is required.
- `"changes"`: the row changes that approving makes (the guide on `rows`). They are
  applied only when a person approves.
- `"held"`: true makes a row that is shown but cannot be approved. Use it to say why
  nothing was prepared: the invoice is already paid, nobody has that name.
- `"at"`: a moment as text, such as `"2027-01-15 09:00"`, when the row should run at a
  later time once it is approved (the guide on `scheduling`).

Returning nothing prepares nothing.

Blank calls a rule inside a read-only transaction, as the person you work for: it
reads what they may read and changes nothing itself. Mark it `STABLE`. Give it a comment that says which values it
reads, because the map shows that comment:

```sql
CREATE FUNCTION org.on_payment_received(fact jsonb) RETURNS SETOF jsonb
LANGUAGE plpgsql STABLE AS $f$
DECLARE
    inv org.invoices;
BEGIN
    SELECT * INTO inv FROM org.invoices WHERE number = (fact->>'invoice')::integer;
    IF NOT FOUND THEN
        RETURN NEXT jsonb_build_object('held', true, 'card', jsonb_build_object(
            'name', 'Payment',
            'meta', 'No such invoice',
            'plan', 'No invoice has the number ' || coalesce(fact->>'invoice', '') || '.'));
        RETURN;
    END IF;
    RETURN NEXT jsonb_build_object(
        'card', jsonb_build_object(
            'name', 'Invoice ' || inv.number,
            'about', jsonb_build_object('sheet', 'invoice', 'key', inv.id::text),
            'meta', 'Payment received',
            'plan', 'Mark the invoice as paid.',
            'done', 'Invoice marked as paid.',
            'amount', to_char(inv.amount, 'FM$999,999,990')),
        'changes', jsonb_build_array(jsonb_build_object(
            'op', 'update',
            'table', 'invoices',
            'key', jsonb_build_object('id', inv.id),
            'set', jsonb_build_object(
                'status', 'Paid',
                'paid_on', coalesce(fact->>'paid_on', current_date::text)))));
END $f$;
COMMENT ON FUNCTION org.on_payment_received(jsonb) IS
    'Reads invoice: the number of the invoice that was paid. paid_on: the day, if said.';
```

A rule is structure. Add or change one with `propose_change` (the guide on `changes`).
