# Changing rows

Rows are changed by a list of changes that a person approves as one row on Today. They
are applied in order, all of them or none.

```json
[{"op": "insert", "table": "jobs", "row": {"customer_id": 7, "title": "Roof repair"}},
 {"op": "update", "table": "jobs", "key": {"id": 3}, "set": {"starts_on": "2027-01-05"}},
 {"op": "delete", "table": "jobs", "key": {"id": 4}}]
```

- `"table"`: the table's name without `org.`. Rows of a view cannot be changed: change
  the table the view reads.
- `"key"`: one row by its primary key, with every column of the key. Read it first.
- `"row"` and `"set"`: column names and values. Leave out what the table fills by
  itself, such as an identity id or a default. An update cannot change the key.
- Values are JSON: text in quotes, numbers bare, true, false and null. A day is text,
  `"2027-01-05"`. An enum is its value as text.
- `"expect"`: for an update or a delete, values the row must still hold when the person
  approves, such as `"expect": {"status": "Open"}`. If the row has changed by then,
  nothing is applied and the row on Today says so. Use it when a change is only right
  for the row as you read it.
- `"as"` names the row a change touched. A later change in the same list uses one of
  its columns with `{"$ref": "name.column"}`. That is how a customer and a first job
  for that customer are added together:

```json
[{"op": "insert", "table": "customers", "row": {"name": "Crestline Roof"}, "as": "new"},
 {"op": "insert", "table": "jobs",
  "row": {"customer_id": {"$ref": "new.id"}, "title": "Inspection"}}]
```

`propose_rows` tries the changes first and keeps nothing of the trial. It refuses, and
says why, when they would not work: a column that does not exist, a value that is
needed and missing, a rule of the table that is broken. Then the changes wait on Today
under your card (the guide on `cards`). One proposal holds at most 200 changes. With `at`
they are made at a later time, by Blank itself (the guide on `scheduling`).

Approving applies them. Undoing puts every row back as it was, and is refused for a row
that was changed again in the meantime.

When the workspace has a rule for what happened, record a fact instead (the guide on
`facts`): the rule writes the changes the way this business does it.
