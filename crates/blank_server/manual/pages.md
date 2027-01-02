# Pages and blocks

A page is a screen of figures, charts and short lists, named in the sidebar like a list.
It is for seeing how things stand at a glance. Blank has a fixed set of blocks. You
choose blocks, give each its values and place them. You cannot draw anything else.

Make a page when the person asks for an overview, a dashboard, a chart, a board, a
calendar or a timeline. In a first build, add one page named Overview when the business
has figures worth seeing at a glance: what is open, what is owed, what is due. Keep a
page small: two or three rows of blocks. A workspace with nothing to count needs no page.

## A page

A page is a function in `org` with a comment that says so:

```sql
CREATE FUNCTION org.page_overview() RETURNS jsonb
LANGUAGE sql STABLE AS $f$
WITH by_stage AS (
    SELECT e.stage::text AS stage, e.place, count(j.id) AS jobs
      FROM unnest(enum_range(NULL::org.job_stage)) WITH ORDINALITY AS e(stage, place)
      LEFT JOIN org.jobs j ON j.stage = e.stage
     GROUP BY e.stage, e.place)
SELECT jsonb_build_object('rows', jsonb_build_array(
    jsonb_build_array(
        jsonb_build_object(
            'kind', 'number',
            'label', 'Jobs',
            'value', (SELECT to_char(count(*), 'FM999,999,990') FROM org.jobs),
            'opens', jsonb_build_object('list', 'job_list')),
        jsonb_build_object(
            'kind', 'number',
            'label', 'Worth in all',
            'value', (SELECT to_char(coalesce(sum(price), 0), 'FM$999,999,990')
                        FROM org.jobs))),
    jsonb_build_array(
        jsonb_build_object(
            'kind', 'chart',
            'shape', 'bar',
            'title', 'Jobs by stage',
            'labels', (SELECT coalesce(jsonb_agg(stage ORDER BY place), '[]'::jsonb)
                         FROM by_stage),
            'series', jsonb_build_array(jsonb_build_object(
                'name', 'Jobs',
                'values', (SELECT coalesce(jsonb_agg(jobs ORDER BY place), '[]'::jsonb)
                             FROM by_stage)))))))
$f$;
COMMENT ON FUNCTION org.page_overview() IS '{"page": {"name": "Overview", "order": 1}}';
```

- The function is named `org.page_<id>`, takes nothing and returns `jsonb`. The id is
  lowercase letters, digits and underscores, starting with a letter.
- The comment gives the page its `"name"` in the sidebar, its `"order"` there, lowest
  first, and its `"group"` when the sidebar has groups (the guide on `lists`). A function
  without that comment is not a page.
- It returns `{"rows": [...]}`: up to forty rows, each a list of up to twelve blocks.
  Most pages need only a few rows; the limits only guard against a runaway page.
- Blank calls it inside a read-only transaction, every time the page is shown: it reads
  anything in `org` and changes nothing. Mark it `STABLE`, and keep it quick: count
  several things in one pass with `count(*) FILTER (WHERE …)`, and index the columns it
  filters and sorts by (the guide on `changes`).
- Every text is made ready to read, as on a sheet. Format money and days yourself with
  `to_char`.
- The down script is `DROP FUNCTION org.page_overview();`.

## Sizing and placing blocks

You decide how big a block is. Put its keys in the block's own object.

- `"width"` is a fixed width in pixels. `"grow"` is the block's share of the width left
  over after the fixed blocks of its row. A block that says neither has `"grow": 1`.
- A row draws its blocks left to right. When the fixed widths and the room growing
  blocks need do not fit the window, the blocks wrap onto the next line in order.
- `"height"` is a fixed height in pixels for a chart, a board, a calendar or a short
  list. Without it each keeps its usual height.
  A sideways bar chart needs about 28 pixels for each label.
- A board block can say `"column_width"` to set how wide each of its columns is in
  pixels. Without it the columns share the board's width, between 240 and 320 pixels
  each.
- A calendar block can say `"weeks"` from 4 to 6 so its grid has at least that many
  week rows. A month that needs fewer keeps the empty rows, so the block stays the
  same height across months. Without it the calendar shows just its month's weeks.
- A short list block can say `"max_rows"` to draw only that many rows before it stops.
  Use `"opens"` so the rest can still be reached.

A key with a value Blank cannot read is ignored, and the block is drawn as if it were
not there.

For example, this page puts a narrow figure beside a wide chart, then a tall board
under them:

```json
{"rows": [
  [{"kind": "number", "label": "Unpaid", "value": "$4,200", "width": 200},
   {"kind": "chart", "shape": "bar", "title": "Jobs by week", "grow": 3, "height": 260,
    "labels": ["Dec 1", "Dec 8"], "series": [{"name": "New", "values": [3, 5]}]}],
  [{"kind": "board", "title": "Jobs", "height": 520, "column_width": 200,
    "columns": [{"name": "New", "value": "New", "cards": []}]}]
]}
```

In the page function you build these same objects with `jsonb_build_object`, adding
the keys as fields.

## The blocks

Every block is a JSON object with a `"kind"`.

A number: one figure with its label.

```json
{"kind": "number", "label": "Unpaid", "value": "$4,200", "note": "3 invoices",
 "tone": "bad", "opens": {"list": "invoice_list", "scope": "Open"}}
```

`"value"` is text. `"note"` is one quiet line under it. `"tone"` is `"good"` or
`"bad"` when the figure is plainly one or the other; leave it out otherwise.

Progress: how far along something is.

```json
{"kind": "progress", "label": "Website launch", "done": 3, "of": 8,
 "note": "3 of 8 tasks done"}
```

`"done"` and `"of"` are numbers.

A chart: bars, a line, or the parts of a whole.

```json
{"kind": "chart", "shape": "bar", "title": "Leads by week",
 "labels": ["Dec 1", "Dec 8", "Dec 15"],
 "series": [{"name": "New", "values": [3, 5, 4]},
            {"name": "Won", "values": [1, 2, 2]}],
 "format": "FM999,990"}
```

`"shape"` is `"bar"`, `"line"`, `"share"` or `"ring"`. Every series has one number for each
label. `"format"` is a `to_char` pattern for the figures.

- A bar chart compares a few things, or one thing over a few periods. With
  `"stacked": true` the series of one label stand on top of each other: use it when they
  add up to a total that matters, such as the jobs of each month by stage. Figures below
  zero cannot be stacked.
- With `"sideways": true` the bars run from left to right, with the labels down the left
  side. Use it for a ranking and for long names, such as the ten largest customers. Give
  the block a `"height"` of about 28 pixels for each label.
- A line shows something over time.
- A share is one bar split into the parts of a whole. A ring shows the same parts as a
  ring, with the total in its middle. Both show the first series only. Keep them to six
  parts; with more, a sideways bar chart reads better.

A bar or a line chart takes up to sixty labels, so a year by week fits. A share or a ring
takes up to twelve.

`"target"` draws a dashed line across a bar or a line chart at a figure to compare against:

```json
"target": {"value": 40000, "label": "Goal"}
```

Colour. The series take six quiet colours in turn: blue, amber, teal, red, violet, green.
Leave it at that unless a colour means something. Then give the series `"color"`: what was
won `"green"`, what was lost `"red"`, the one that matters least `"grey"`. A share or a
ring takes `"colors"`, one name for each label. Keep one colour for one thing on every
chart of a page.

A person who points at a bar, a point or a part reads its exact figures. You do nothing
for that.

`"opens_each"` makes a chart a way in. It has one entry for each label: what a click on
that label's bars, point or part opens, written as `"opens"` is (below), or `null` for a
label that opens nothing. Give it whenever a list holds the rows a figure counts:

```json
{"kind": "chart", "shape": "bar", "title": "Jobs by stage",
 "labels": ["Quoted", "Scheduled", "Done"],
 "series": [{"name": "Jobs", "values": [8, 5, 21]}],
 "opens_each": [{"list": "job_list", "scope": "Quoted"},
                {"list": "job_list", "scope": "Scheduled"},
                {"list": "job_list", "scope": "Done"}]}
```

`"opens"` on a chart is what a click on its title opens.

`"periods"` lets the person choose the time a chart covers. Give up to five, each with a
short `"name"` and its own `"labels"` and `"series"`, and its own `"target"` and
`"opens_each"` when it has them. Leave the chart's own `"labels"` and `"series"` out. The
first period shows first.

```json
{"kind": "chart", "shape": "bar", "title": "Money in",
 "periods": [
   {"name": "This month", "labels": ["Week 1", "Week 2", "Week 3", "Week 4"],
    "series": [{"name": "Paid", "values": [4200, 6100, 3900, 7400]}]},
   {"name": "This year", "labels": ["Jan", "Feb", "Mar"],
    "series": [{"name": "Paid", "values": [18200, 21500, 19900]}]}],
 "format": "FM$999,999,990"}
```

Name a period the way people say it: `This month`, `Last month`, `This year`. The page
function works every period out each time the page is shown, so keep each query quick.

Rows: a short list, such as what is due this week.

```json
{"kind": "rows", "title": "Due this week",
 "rows": [{"name": "Roof repair", "detail": "Crestline Roof", "amount": "Dec 23",
           "sheet": "job", "key": "31"}],
 "opens": {"list": "job_list"}}
```

A row is written as in a sheet's group. Give at most ten rows; `"opens"` leads to the
rest.

A board: things as cards, in one column for each step.

```json
{"kind": "board", "title": "Jobs",
 "columns": [{"name": "New", "value": "New",
              "cards": [{"name": "Roof repair", "detail": "Crestline Roof",
                         "amount": "$6,500", "sheet": "job", "key": "31",
                         "row": {"id": 31}}]},
             {"name": "Won", "value": "Won", "cards": []}],
 "move": {"table": "jobs", "column": "stage"}}
```

Give every step a column, also an empty one, in the order of the steps. A card's
`"row"` is the primary key of its table row. With `"move"`, a person can move a card to
another column: Blank then sets the named column of that row to the `"value"` of the
column the card lands in. That is a change by hand, so the rules of the table hold.
Leave `"move"` out when a status must not be set by hand.

A board on a page is for an overview beside figures and charts. When the person wants
the rows of one list as a board, a calendar or a timeline, give that list `"show_as"` (the
guide on `lists`): it needs no function, and the list's search and filters work on it.

A calendar: things by their day.

```json
{"kind": "calendar", "title": "Jobs starting",
 "items": [{"day": "2026-12-23", "name": "Roof repair", "detail": "Crestline Roof",
            "sheet": "job", "key": "31"}]}
```

`"day"` is `YYYY-MM-DD`. Give the items of the last month and the next three.

An item that lasts several days says its last day too, as `"end": "2026-12-26"`, and is
shown as one bar across them.

A calendar on a page only shows. When the person wants to plan the rows of one list by
day, to move them and to add from a day, give that list `"show_as"` (the guide on
`lists`).

A timeline: things as bars from their first day to their last, one under another.

```json
{"kind": "timeline", "title": "Jobs under way",
 "bars": [{"name": "Roof strip", "detail": "Crestline Roof", "start": "2026-12-21",
           "end": "2026-12-24", "id": "31", "sheet": "job", "key": "31"},
          {"name": "Ridge caps", "detail": "Crestline Roof", "start": "2026-12-28",
           "end": "2026-12-29", "id": "32", "after": "31", "sheet": "job", "key": "32"}]}
```

`"start"` and `"end"` are `YYYY-MM-DD`. Without `"end"` a bar is one day long. To draw an
arrow from one bar to the next, give the first an `"id"` and name it in the second's
`"after"`: one id, or a list of them. Give up to 200 bars, in the order they should
stand.

A timeline on a page only shows. When the person wants to plan the rows of one list over
time, to move them, make them longer and link them, give that list `"show_as"` (the guide
on `lists`).

Text: a heading, a few words, or both.

```json
{"kind": "text", "heading": "This month", "body": "Figures count jobs that have started."}
```

An action: a button. The guide on `actions` says what stands behind it.

```json
{"kind": "action", "label": "New lead", "act": "new_lead",
 "ask": [{"name": "name", "label": "Name", "kind": "text", "required": true}]}
```

`"opens"`, where a block has it, is what a click on the block shows: a list, as
`{"list": "job_list"}`, or a sheet, as `{"sheet": "job", "key": "31"}`. The list is named
by its view. A list can be opened already narrowed:

- `"scope"`: one of the list's tabs, by its value.
- `"filters"`: up to six conditions on the list's columns, each a column by its name with
  `"keep"` for the values to keep, or `"from"` and `"to"` for a range of a number, a day
  or a moment, both ends included: `{"column": "Due", "to": "2026-12-20"}`.

The person sees the filters as their own and can change or remove them. Use them so that a
figure and what it opens always agree: a tile that says `3 invoices overdue` opens exactly
those three.

A block that cannot be read is left out, and the rest of the page is shown.

## Figures above a list

A list can show up to four `number` or `progress` blocks above its table. Its comment
names the function that gives them, beside its other settings:

```sql
CREATE FUNCTION org.job_tiles(scope text) RETURNS jsonb LANGUAGE sql STABLE AS $f$
    SELECT jsonb_build_array(
        jsonb_build_object('kind', 'number', 'label', 'Jobs',
                           'value', to_char(count(*), 'FM999,999,990')),
        jsonb_build_object('kind', 'number', 'label', 'Worth',
                           'value', to_char(coalesce(sum(j.price), 0), 'FM$999,999,990')))
      FROM org.jobs j
     WHERE scope IS NULL OR j.stage::text = scope
$f$;
COMMENT ON VIEW org.job_list IS '{"list": {"name": "Jobs", "order": 2, "tiles": "job_tiles"}}';
```

It is called like a list's `"aside"`: with NULL for the whole list, and with a scope's
value for that part of it. Setting a comment replaces it, so write the list's other
settings again with it.

## Blocks on a sheet

A sheet's function can return `"blocks"`: a list of `number`, `progress`, `chart` and
`rows` blocks. They are shown between the sheet's fields and its groups. Use them for
what belongs to that one thing: how far a project is, what a customer has spent by
month.

```json
"blocks": [{"kind": "progress", "label": "Tasks", "done": 3, "of": 8}]
```

## What to tell the person

A page is structure: make it with `try_change` and `propose_change`. On its card, name
the page and say in a few words what it shows.
