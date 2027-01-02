# Lists

A list is a table or a view in `org` whose comment says so, as JSON:

```sql
COMMENT ON VIEW org.job_list IS '{"list": {"name": "Jobs", "order": 2}}';
```

Make a view for a list, not the bare table. The view names its columns the way people
read them, brings in the names of related things, and sorts the rows. Every view runs
with the rights of whoever reads it, and joins with `LEFT JOIN`, so that a person sees
every row of theirs even when they may not see what it links to (the guide on `people`):

```sql
CREATE VIEW org.job_list WITH (security_invoker = true) AS
SELECT j.title AS "Job", c.name AS "Customer", j.starts_on AS "Starts",
       j.price AS "Price", j.stage AS "Stage",
       j.id AS job_id, j.customer_id AS customer_id
  FROM org.jobs j LEFT JOIN org.customers c ON c.id = j.customer_id
 ORDER BY j.starts_on DESC NULLS LAST, j.id DESC;
COMMENT ON VIEW org.job_list IS
    '{"list": {"name": "Jobs", "order": 2, "scope": "Stage", "aside": "job_aside",
               "formats": {"Price": "FM$999,999,990"},
               "links": {"Job": {"sheet": "job", "key": "job_id"},
                         "Customer": {"sheet": "customer", "key": "customer_id"}}}}';
```

## What the window shows

- Every column in the view's order, under the column's own name. Name columns in
  sentence case, in double quotes: `"Next step"`.
- The rows in the order the view gives them, so end the view with `ORDER BY`, and give the
  table an index in that order (the guide on `changes`).
- Numbers with digit grouping: 12,400. Give money a format of its own, or 1200.50
  shows as 1,200.5.
- Days as Dec 19, or Dec 19, 2025 in another year. Moments as Dec 19, 9:12 am.
- Anything else as its text. A true or false column shows the words true and false:
  write the word people should read, `CASE WHEN paid THEN 'Paid' ELSE 'Open' END`.

A person can rename, hide and reorder a list's columns for themselves. That changes
only what they see, never the view. A request says so when it matters: `"Assigned
to" is shown as "Owner"`. When the person names a column you do not find, look for
it there. Do not rename the view's column to match unless they ask for that.

## Laying out the columns

How a list's columns stand is yours to decide, as the window's width allows. A
list with no layout gets the app's plain default: each column as wide as its
name and values need, with numbers at the right. Give `"layout"` in the list's
settings to say more:

```sql
COMMENT ON VIEW org.job_list IS
    '{"list": {"name": "Jobs", "order": 2,
               "layout": {"columns": {
                   "Job": {"grow": 2},
                   "Customer": {"width": 180},
                   "Price": {"width": 90, "align": "right"}}}}}';
```

All keys are optional and any bad value is ignored, keeping the rest:

- `"layout"`: the object holding what you arrange for the list. The guide on
  `editing` has the new-row form's part of it.
- `"columns"`: an object by column name. A column you leave out, or give no
  `"width"` and no `"grow"`, is sized as the app's default.
  - `"width"`: a fixed width in pixels.
  - `"grow"`: its share of what the fixed columns leave over. `2` takes twice
    as much of that room as `1`.
  - `"align"`: `"left"`, `"right"` or `"center"`, where the column's name and
    values sit. Without it a number column is right and everything else is left.

What a person arranges for themselves (their own order, hidden columns and names)
still sits on top of your layout. When the window is too narrow for every column,
trailing columns are left out as they are for any list.

## Showing a list as a board, a calendar or a timeline

The same rows can be shown in more than one way. Give a list `"show_as"`, and a switch
beside its search field lets each person turn the table into a board, a calendar or a
timeline and back. Blank remembers what each person chose for each list.

```sql
COMMENT ON VIEW org.job_list IS
    '{"list": {"name": "Jobs", "order": 2,
               "show_as": {
                   "board": {"by": "Stage", "name": "Job", "detail": "Customer",
                             "amount": "Price"},
                   "calendar": {"day": "Starts", "end": "Ends", "name": "Job",
                                "detail": "Customer"},
                   "timeline": {"start": "Starts", "end": "Ends", "name": "Job",
                                "detail": "Customer", "after": "after_job_id"}}}}';
```

Every value is the name of one of the view's columns. Give one of the three, two or all.

A board shows each row as a card, in one column for each value of `"by"`:

- `"by"`: needed. An enum column gives a board column for every value of the enum, in
  the enum's order, also the ones no row has. So does a text column whose `"edit"`
  entry has `"choices"`. Any other column gives only the values the rows hold. It may
  be the list's `"scope"` column.
- `"name"`: the card's first line. Without it, the list's first column.
- `"detail"`: a quiet line under the name.
- `"amount"`: a short text under that, such as a price or a day.

A calendar shows each row on its day, a month or a week at a time:

- `"day"`: needed. A date column, or one that holds a day and a time.
- `"end"`: a second column of the same kinds, for rows that last: a job from Monday to
  Thursday, a visit from 9:00 to 10:30. The row then shows on every day from `"day"`
  through `"end"`.
- `"name"` and `"detail"`: as on a card.

The week shows the hours down its side. A row with a time of day stands at its hour and
lasts to its `"end"`, or an hour without one. A row without a time, and a row that ends on
a later day, stands in a line of its own above the hours. So give the calendar a column
that holds a time when people plan by the hour, and a plain date when they plan by the day.

A timeline shows each row as a bar from its first day to its last, one row under another,
with today marked. People know it as a Gantt chart:

- `"start"`: needed. A date column, or one that holds a day and a time.
- `"end"`: the last day. Without it every row is one day long.
- `"name"` and `"detail"`: as on a card.
- `"after"`: a column of the view that carries the key of the row this row comes after.
  Blank draws an arrow from that row's bar to this one, and draws it red when this row
  starts before that one ends. The view must carry the column. Blank does not show it among
  the list's columns, like a column that is only a key of `"links"`. It works for a list
  whose `"rows"` key is one column.

```sql
ALTER TABLE org.jobs ADD COLUMN after_id bigint REFERENCES org.jobs (id) ON DELETE SET NULL;
-- in the view: j.after_id AS after_job_id
```

What a person can do there follows from the list's `"rows"` and `"edit"` (the guide on
`editing`):

- When `"edit"` names the `"by"` column, a person can drag a card to another column.
  Blank then sets that column of the row to the value of the column the card lands in.
- When `"edit"` names the `"day"` column, a person can drag an item to another day, and in
  the week to another hour. Name the `"end"` column too when the calendar has one: the
  item then keeps its length, and in the week a person can pull its lower edge to change
  when it ends. When the list also lets rows be added, a click on a day, or on an hour in
  the week, opens the new-row form with the day and the time filled in.
- When `"edit"` names the `"start"` column, and the `"end"` column when the timeline has
  one, a person can drag a bar to other days and pull either end to make it longer or
  shorter.
- When `"edit"` names the `"after"` column, a person can draw an arrow from one bar to
  another and take one away. Write it as any other entry, with the column of the view as
  its name: `"after_job_id": "after_id"`.
- All of these are changes by hand, so the rules of the table hold. A time of day is kept
  when a row is moved to another day. Leave a column out of `"edit"` when it must not be
  set by hand: the view still shows, and that part of it cannot be dragged.

The search field, the filters and the list's tabs narrow all three as they narrow the
table. None of them cuts a large list short: a board column shows its true count and
its first 50 cards, a calendar day its true count and its first items, a timeline the
rows of the days in view, and each offers the rest. A table shows its rows a page at a
time.

Give a board to a list whose rows move through steps, such as a stage or a status. Give a
calendar to a list whose rows have a day people plan by, such as a visit or a due date.
Give a timeline to a list whose rows last and run beside or after one another, such as
jobs, projects or bookings. Leave `"show_as"` out for a list with none of these. A view
that names a column the list does not have is left out, and the others stay.

When a person asks for a board, a calendar, a timeline or a Gantt chart of what a list
holds, this is the answer. Do not make a second list or a page for the same rows.

Before you propose it, try the change and look at the list with `"as"` (the guide on
`layout`).

## Settings

All are optional, inside `{"list": {...}}`.

- `"name"`: what the sidebar calls the list. Without it, the view's own name.
- `"order"`: a whole number. Lists and pages stand in the sidebar lowest first.
- `"group"`: the group the list stands under in the sidebar, such as `"Work"` (below).
- `"layout"`: how you arrange the list's columns (above) and its new-row form
  (the guide on `editing`).
- `"show_as"`: the list also shown as a board, a calendar, a timeline or several (above).
- `"formats"`: a `to_char` pattern for a number or date column, by column name:
  `"FM$999,999,990"` writes whole dollars, `"FM$999,999,990.00"` writes the cents too.
- `"links"`: the cells that open a sheet. `{"Customer": {"sheet": "customer", "key":
  "customer_id"}}` makes a cell under Customer open the sheet `customer` for the value
  the same row holds in the column `customer_id`. A column that is only named as a key
  is not shown, so a view can carry ids without showing them. Make the sheet in the
  same change or before: see the guide on `sheets`.
- `"scope"`: the column that splits the list, such as `"Stage"`. That column is not
  shown. Its values are offered beside the list's title with a count each: in the
  order of an enum's values, or by the alphabet for text. At most twelve are offered.
- `"aside"`: the name of a function `org.<name>(scope text)` that returns text. Its one
  line is shown beside the title, as it is: `$312,400 open`. It is called with NULL for
  the whole list, and with a scope's value for that part of it:

```sql
CREATE FUNCTION org.job_aside(scope text) RETURNS text LANGUAGE sql STABLE AS $f$
    SELECT to_char(coalesce(sum(j.price), 0), 'FM$999,999,990') || ' in all'
      FROM org.jobs j
     WHERE scope IS NULL OR j.stage::text = scope
$f$;
```

- `"rows"`, `"edit"`, `"add"` and `"delete"`: what a person may change by hand in the
  list. `"rows"` names the table behind a row and `"edit"` the column behind each
  value. Give every list you make both: the guide on `editing` says how.
- `"tiles"`: the name of a function `org.<name>(scope text)` that returns up to four
  figures, shown above the table. The guide on `pages` says how.

## Groups in the sidebar

The sidebar names every list and page. When there are many, they stand under groups, such
as Sales, Work and Money. A group is one more word in the comment, the same for a list and
a page:

```sql
COMMENT ON VIEW org.job_list IS '{"list": {"name": "Jobs", "order": 5, "group": "Work"}}';
COMMENT ON FUNCTION org.page_crew_week() IS
    '{"page": {"name": "Crew week", "order": 6, "group": "Work"}}';
```

Nothing else holds a group. It is there while a list or a page names it, and gone with the
last one. `"Work"` and `"work"` are two groups, so write it as the others have it.

Lists and pages share one row of numbers. In a group they stand by `"order"`, and a group
stands where its lowest number stands. So number them through, one group after the other: 1
to 4 in the first, 5 to 8 in the second. What has no group stands above all groups.

The map (`workspace` without `show`) ends with the sidebar as the person sees it: each group
with its lists and pages, and the number of each. Look there first. The person can drag a
list or a page to another place, so it can have changed since you last looked.

When to give groups:

- Up to about eight lists and pages together need none. Leave `"group"` out.
- With more than that, give every one a group: three to six groups, each with at least two
  lists or pages in it. Name them in one or two words of this business, as a person would
  label folders: Sales, Work, Money, Supplies. No "Other", and no group for one list alone.
- A new list goes into the group it belongs to, beside the list it is used with. Make a new
  group only when it fits in none of them and something else belongs there too.
- When you add a list, there are more than eight then, and none has a group, give all of them
  groups in the same change. The card's `"plan"` says so, and it has one fact for each group:
  `{"label": "Sales", "value": "Leads, Customers, Quotes"}`.
- When the person names a group themselves, do just that, also for one list alone and with
  fewer than eight lists.
- When the person says that there are too many lists, groups are the answer, or better
  groups when there are some. Never drop a list for it.

The person sees the group before they approve. The card of a new list or page that gets
one says it as a fact: `{"label": "Group", "value": "Work"}`. In the preview of a new
workspace the groups stand in its sidebar.

To move what is there already, do not write its comment again. This changes only the group
and the number in it, and leaves the rest as it is:

```sql
SELECT blank.arrange_sidebar('[{"list": "quote_list", "group": "Money", "order": 9},
                               {"page": "cash_flow", "order": 10}]');
```

`"list"` is the view's name, `"page"` the page's id. What you leave out stays as it is, and
`"group": null` takes the list out of its group. It is a change to the structure: give it to
`try_change` as the up script, and the same call with the old groups and numbers as the down
script.

- "Put Quotes under Money": one entry with the group and a free number. When no number is
  free at the place they mean, move up the ones behind it in the same call.
- "Rename the group Work to Jobs": an entry with `"group": "Jobs"` for every list and page
  that stands under Work, without `"order"`.
- "Take the groups away": `"group": null` for every one.

Its card says it as the person did: the name is "Quotes under Money", the plan "Move Quotes to
the group Money in the sidebar."

## Changing a list

Read the list as it is first: `workspace` with `show` set to the view's name gives the
view and its comment word for word. The down script needs them.

A list keeps its `"group"` and its `"order"` unless the person asks to move it.

A view whose columns change cannot be altered in place. Drop it and make it again, and
set its comment again in the same script: a view without its comment is no longer a
list.

```sql
DROP VIEW org.job_list;
CREATE VIEW org.job_list WITH (security_invoker = true) AS
SELECT j.title AS "Job", c.name AS "Customer", j.price AS "Price",
       j.id AS job_id, j.customer_id AS customer_id
  FROM org.jobs j LEFT JOIN org.customers c ON c.id = j.customer_id
 ORDER BY j.id DESC;
COMMENT ON VIEW org.job_list IS '{"list": {"name": "Jobs", "order": 5, "group": "Work"}}';
```

The down script is the same three statements with the old view and the old comment.
