# How screens are laid out

## Who decides

You arrange the screens of the workspace: how wide a column in a list or a field
in a form is, what sits beside what, what is grouped together, and how much room a
chart or a block gets. Blank draws exactly what you say with its own parts, and
decides only how a part itself looks: its type, colors, corners and the padding
inside it.

The frame is not yours to arrange: the sidebar, the bar at the bottom, the two
columns of Today and of Scheduled, Settings, the first-run steps, and the pane a
record opens in beside a list.

A screen you have not arranged is drawn the plain way Blank draws it today: the
columns of a list share the width, fields stack in pairs, blocks of a page share
their row evenly. That default is often not good. Arrange the screens you build.

## How sizes are said

The same words say the sizes on every screen. Where each screen keeps its layout,
and the keys its items have, are in that screen's chapter (`lists`, `editing`,
`sheets`, `pages`).

- A layout is a list of **rows**, drawn top to bottom. A row is a JSON list of
  **items**, drawn left to right.
- An item may say `"width": <number>`: that many pixels wide, fixed.
- Or it may say `"grow": <number>`: its share of what the fixed items of the row
  leave over. `"grow"` is a positive number. An item that says neither has
  `"grow": 1`, so a row of plain items is split evenly.
- `"align"` is `"left"`, `"right"` or `"center"`, where a part has content to
  align: a list column, a number.
- `"height": <number>` gives a part that has no natural height its height in
  pixels: a chart, a board, a calendar, a timeline.
- `"lines": <number>` gives a text field of several lines its number of lines.
- When the fixed widths of a row do not fit the window, its items wrap onto the
  next line in order. A list's columns are the exception: they do not wrap, and
  when the window is too narrow for every column the ones that do not fit are
  left out, as they are today.
- The gaps between items and between rows are the app's, not yours.

Blank reads a layout leniently. A key it does not know is ignored, and a value it
cannot read is skipped for that one item and the rest is still drawn.

One row with a fixed item and two sharing the rest, then one item of a given
height:

```json
[[{"width": 220}, {"grow": 2}, {"grow": 1}],
 [{"height": 180}]]
```

Each item also holds what that screen's chapter says it holds, such as a column
or a field; this example shows only the sizes. The first item is 220 px wide, and
the next two share what is left two shares to one. The second row has one item
180 px high.

## Where things always are

These are fixed by Blank, whatever layout you write:

- The sidebar runs down the left side of the window. At its top is Blank's mark, then
  come `Today`, `Scheduled`, `Email` and `WhatsApp`, then the lists and pages, and at
  the bottom `Settings`. The open one is marked. A list has the number of its rows
  beside it. `"group"` and `"order"` in the comment of each list and page say where it
  stands (the guide on `lists`): first what has no group, then the groups, each under its
  name. As long as nothing has a group, every page comes first and then every list.
  A click on a group's name folds it. A person who may change the workspace can drag a
  list or a page to another place. The button at the top hides the sidebar. In a window
  narrower than 800 px it is hidden, and the same button opens it over the screen.
- On a list the person may add to, a `New row` line sits under the rows. An empty
  list offers a `New row` button in its empty state. Either opens the new-row form
  directly under the column names.
- The search field and `Filter` sit at the right end of a list's header line.
  Search narrows the rows to what matches as the person types. `Filter` opens the
  row of filters above the column names, where the chosen filters show as chips.
- A list split into processes (one with a `"scope"`) offers them beside its title:
  `All` first, then each process with its count, in the order of an enum's values
  or the alphabet. Saved views, when the list declares them, follow after a
  divider in the order the list gives them.
- A record opens beside its list in a window 1000 px wide or more: the list at the
  left, the record in a pane at the right with a line between them. Narrower than
  that, or opened from Today or from another record, it opens over the whole
  window with a back link at its top left.
- A record's actions sit under its title and the line below it, at the left, above
  its fields. The first action is the main button only when it is the only one.
  The first three show as buttons and any more under a three-dot menu.
- Today has two columns: the rows at the left, grouped under small headings, and
  the picked row's detail at the right. `Approve` (or `Approve 12` for a batch) is
  the one button in the right column, under the row's plan; once approved it is a
  quiet `Undo`. For a row that waits, needs a look or failed, a three-dot menu
  sits beside the row's name at the top of that column; its one item is `Delete`,
  which takes the row off Today for good.
- Scheduled has two columns like Today: at the left a search field and the actions with a
  time, under `Running`, `Scheduled` and `Completed`, and at the right the picked one.
  There the person changes its time, runs it now, cancels it, stops it, takes it back or
  tries it again.
- Notices appear in a stack at the bottom right of the window, just above the bar.
  A notice about a change made by hand, an action, or a new arrangement of a
  list's columns offers `Undo` at its right end. A notice that says things wait on
  Today offers `Show` instead.
- The bar at the bottom is the field where the person types a request.
- Settings opens when the person clicks `Settings` at the bottom of the sidebar.

## Best principles

These are advice, not rules. The person's wish wins over every one of them.

- Size a field by what goes in it, and never so narrow that a usual value is cut.
  A hidden name or phone number makes the person click just to read it.
- Put related fields on one row and unrelated ones on another. A person reads a row
  as one thought about one thing.
- Put the field used most often first, and the one that identifies the thing before
  the rest. The eye should land on it without searching.
- Keep a row of a form to two or three fields. A row that runs the whole width is
  slow to scan.
- Give a text of several lines a row of its own, with enough `lines` to show a
  usual answer. A note squeezed beside a short field hides its ends.
- In a list, put the column that names the row first and make it the widest. Names
  are what a person scans for, and a cut name is no help.
- Keep numbers and money right-aligned and only as wide as their usual value, and
  dates a fixed width. Figures lined up by their ends can be compared at a glance.
- In a list, keep the few columns a person acts on next, and leave the rest to the
  record. A table with too many columns hides the ones that matter.
- On a record, put what identifies the thing and what the person acts on at the top
  left: its name, its standing, its main action. Everything else is read after.
- Put a record's fields in the order the person thinks about the thing. Do not
  stretch one field across the row just to fill space.
- On a page, put the few figures that matter at the top and give every chart and
  board room to show its shape. A squeezed chart says nothing.
- Group what belongs together and keep unlike things apart. A long row of
  unrelated fields or figures is read slowly.
- Keep a block to one idea. Two figures that answer different questions on one row
  do not help the person compare them.

## Look at what you make

The `look` tool gives you a picture of a screen as the person sees it, at the size of
their window: Today, a list, a list as its board, its calendar or its timeline, a list
with its new-row form open, a sheet or a page.

- Use it when the person talks about how something looks or where something is.
  A picture answers that better than the layout does.
- After `try_change` on a change that changes a screen, give `tried`, the number
  `try_change` answered with, to see the screen as it would be after that change
  before you propose it. Nothing is kept. Fix what looks off first: a cut word,
  fields that are uneven or cramped, an empty block, a column far wider than its
  values.
- After you give a list `"show_as"`, look at it with `"as"` set to `"board"`,
  `"calendar"` or `"timeline"`. For a calendar give the `"month"` most of its rows fall
  in, or a `"week"` (any day in it) to see the hours. For a timeline give the `"month"`
  its bars begin in. Is each card's first line the thing's name, are the columns the
  steps in their order, do the items sit on the days and at the hours they should, does
  each bar run from its first day to its last?
- A look takes a few seconds. Do not look for a change that changes no screen,
  such as adding rows.
- When there is no picture and the tool says why, go on without one. Do not tell
  the person unless they asked about looks.

## The first build

When you build a workspace's first lists, records and pages, arrange each one as
the best principles say. Look at the main ones, the lists the person will use every
day and the Overview page, before you propose them.
