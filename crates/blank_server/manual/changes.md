# Changing the workspace's structure

Tables, columns, types, views, functions and their comments are structure. A change to
structure is two SQL scripts:

- up makes the change;
- down undoes it, and leaves the workspace exactly as it was.

Blank tries both before anything is kept: up, then down, inside a transaction that is
rolled back. A change is refused when a script fails, or when after down anything in
`org` differs from before, a single row included. `try_change` does this and says what
the change would add, remove or alter. Call it until the change passes. Its answer then
ends with a number for what was tried. Call `propose_change` once with that number in
`tried`: it tries the change again and puts it on Today. Do not send the scripts a
second time. With `at` it waits for that time once it is approved (the topic
`scheduling`). Blank keeps a tried change for half an hour; when it says it no longer has
one, send `up`, `down` and `rows` to `propose_change` yourself. Nothing changes until a
person approves. Approving runs up. Undoing runs down, and is refused once rows were put
into what the change made, so that nothing a person entered is lost.

## Scripts

- Any number of statements, with semicolons between them.
- Write every name with its schema: `CREATE TABLE org.suppliers`, never `CREATE TABLE
  suppliers`.
- Everything lives in `org`. A script cannot reach another schema, a file or a setting.
  It may make people and groups, and say who sees what: read the guide on `people`.
  It cannot begin or commit a transaction, make a temporary table, or use `CREATE INDEX
  CONCURRENTLY`.
- down undoes up in reverse: what was made last is dropped first.
- A script may fill what it makes: it can insert rows into a table it has just created.
  It must not change rows that were there before, because down could not put them back.
  Change those with `propose_rows`.

## Tables

- Give every table a primary key, or its rows cannot be changed from Today:
  `id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY`.
- Link tables with `REFERENCES org.other(id)`. Say `NOT NULL` where a value is needed.
- For a fixed set of choices make an enum, with its values written the way people read
  them: `CREATE TYPE org.job_stage AS ENUM ('New', 'Won', 'Lost')`.
- Money is `numeric(12,2)`. A day is `date`. A moment is `timestamptz`.
- A file is a text column marked with `"as": "file"` when a person changes it. Blank fills
  it when a person adds a file; never write a value into it in a script, and leave it
  nullable so a row can be added without it. The one exception is a file you made yourself
  (the topic `files`).
- Comment what is not obvious: `COMMENT ON COLUMN org.jobs.price IS 'Before tax.'`.
- Index what the screens read. A table may come to hold a hundred thousand rows, and
  without an index every look at its list reads all of them. In the change that makes a
  table or a list, give the table an index for:
  - the order of its list's view, column for column and in the same direction:
    `CREATE INDEX jobs_by_start ON org.jobs (starts_on DESC NULLS LAST, id DESC);` for a
    view that ends with `ORDER BY j.starts_on DESC NULLS LAST, j.id DESC`;
  - every column that references another table;
  - the column behind a list's `"scope"`, a board's `"by"`, a calendar's `"day"` and a
    timeline's `"start"`;
  - the columns a page's function filters or sorts by.

  Name each index. An index goes when its table is dropped, so a down script drops only
  an index that was added to a table that stays: `DROP INDEX org.jobs_by_start;`.

A new kind of thing is usually three pieces: its table, a list that shows it (the guide
on `lists`) and a sheet that opens from the list (the guide on `sheets`). Put them in
one change, so that one approval adds a screen that works. When the lists stand under
groups, the new one gets its group too (the guide on `lists`).

The up script:

```sql
CREATE TABLE org.suppliers (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL,
    phone text);
CREATE INDEX suppliers_by_name ON org.suppliers (name);
CREATE VIEW org.supplier_list WITH (security_invoker = true) AS
SELECT s.name AS "Supplier", s.phone AS "Phone", s.id AS supplier_id
  FROM org.suppliers s
 ORDER BY s.name;
COMMENT ON VIEW org.supplier_list IS '{"list": {"name": "Suppliers", "order": 5}}';
```

The down script:

```sql
DROP VIEW org.supplier_list;
DROP TABLE org.suppliers;
```

## Changing what exists

- Read it first, word for word: `workspace` with `show` set to its name. The down
  script needs the old definition.
- Adding a column: `ALTER TABLE org.jobs ADD COLUMN due_on date`, undone by `ALTER
  TABLE org.jobs DROP COLUMN due_on`. A list does not show a new column by itself:
  change its view too. A file column is added the same way as `text`, with
  `{"column": "contract", "as": "file"}` in its `"edit"`.
- A view whose columns change must be dropped and made again. Whatever reads it must
  be dropped first and made again after it, in the same script. Set every comment
  again.
- `CREATE OR REPLACE FUNCTION` keeps a function's comment. The down script then holds
  the old function in full.
- Dropping a table or a column that holds values cannot be undone by a script, so it
  is refused. Say so in plain words instead of trying another way.

## A change in parts

A change that makes several things is built in parts, so that you write each part once.
A new workspace is such a change, and so is a new area with several lists.

- Try the first part with `try_change` as usual. Its answer ends with a number.
- Try the next part with `after` set to that number, and with `up` and `down` for the
  new part alone. Blank runs the parts before it first, tries yours on top of them and
  says what your part adds. Its answer ends with a new number, which stands for
  everything so far.
- Go on like that. One part is one thing a person would name: a list with its tables
  and its sheet, a page, a rule. A part's down undoes that part alone.
- When a part fails, nothing of it is kept and the number before it still stands. Write
  that part again, with the same `after`. Never send an earlier part again.
- When an earlier part needs a correction, do not write it again either. Add a small
  part on top that alters what it made, with a down that alters it back.
- When the last part has passed, call `propose_change` once with its number in `tried`.
  The person gets one row on Today, and one approval makes all of it. Undoing takes all
  of it back.

To see the parts work together, try sample rows on top of them: call `try_change` with
`after`, `rows` and `checks`, and no scripts. The rows are in place while the checks
run, and `look` shows any screen with them in it, by the number the answer gives. That
number is for testing alone, and nothing can be built on it. Go on with the number
before it, and propose that one, so that no sample row reaches the person's workspace. For
a new workspace, give the number with the samples too, in `examples`: the person sees them
in the preview, and they never reach the workspace either.

## What propose_change takes

- `title`: one plain sentence for the record, such as "Add a list of suppliers".
- `tried`: the number `try_change` gave for the change. It stands for `up`, `down` and
  `rows` as they were tried.
- `up` and `down`: the scripts, only when you give no `tried`.
- `card`: what the row on Today says (the guide on `cards`).
- `examples`: only for a new workspace: the number of a try whose rows are its example
  records (the topic `start`).
- `replaces`: the number of a row on Today that this change takes the place of. The old row
  goes, its examples and what you leave out of `card` stay. Use it for a change to a
  workspace the person has not approved yet (the topic `start`), and when they correct a
  change to the structure that still waits.
- `add_examples`: with `replaces`, example rows for what is new, in the shape the topic
  `rows` describes.

## A change with its rows

When new structure needs rows to be useful (a new column and its values, a new list
and its first rows, a new status and the things that move into it), give the rows to
`try_change` in `rows`, in the shape the topic `rows` describes. The number it answers
with stands for the rows too. They are tried and applied after the structure change, as
one step with it, and the person approves once. Never tell the person to approve and
then ask again.

In a change built in parts, give the rows with the last part. They are applied after
all the parts.
