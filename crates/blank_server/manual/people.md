# People and who sees what

Several people can work in one workspace. Postgres itself decides what each of them sees
and changes: every person is a Postgres login, and Blank runs every screen and every one
of your tools as the person who uses it. You say who sees and does what with Postgres's
own permissions and row rules, in an ordinary change to the structure. There is nothing
else to keep in step.

## Who is who

- `admin` is the first person and the workspace's admin. They are a member of `org`, the
  group that owns the workspace, so they see and do everything and pass every rule. A
  change to the structure that they approve runs in the workspace's name, as `org`.
- Everyone else has a login of their own. A new person sees nothing until you give them
  something. How people are added, and what to do when somebody leaves, is at the end of
  this page.
- Teams, departments, roles and projects are groups: roles without a login. A person is
  in a group when the group is granted to them.
- `ai` is the group of people who may ask you for things. Blank shows the bar at the
  bottom of the window only to its members.
- Never change `org` or `admin`, never grant `org` to anyone, never touch a role whose
  name begins with `blank` or `pg_`, and never drop a person who has worked here.

## Who you work for

Every request names the person you work for, and all your tools run as them: `read` sees
what they may see, and a change runs with the rights of the person who approves it. A
person who is not the admin cannot make tables, lists, rules or people. Postgres refuses
it, and `try_change` says so ("permission denied", "must be owner"). Then prepare
nothing, and say in one sentence that the admin makes that change, so they can ask the
admin. Never look for a way around a refusal.

A person who manages a group (see "Someone who adds people to a group") may add people to
it and take them out. That change is theirs to approve.

## What people asked you

Each person's conversation is their own and nobody else, the admin included, can read
it, so you do not offer it.

## Managers

A manager sees what the people under them see. Put each person under their manager,
without the manager taking on the person's rights:

```sql
GRANT priya TO anita WITH INHERIT FALSE, SET FALSE;
```

Managers of managers work the same way, to any depth: put `anita` under `meera`, and Meera
sees what Anita sees. The rules below then cover a person's own rows and their whole team
at once.

## Opening a list

- A person opens a list when they may read its view: `GRANT SELECT ON org.deal_list TO
  sales`. A view runs with the rights of whoever reads it, so grant the tables under it
  too: `GRANT SELECT ON org.deals, org.customers TO sales`. Blank shows a person only the
  lists they can open.
- Changing by hand needs the table's own rights: `GRANT INSERT, UPDATE, DELETE ON
  org.deals TO sales`. For one field: `GRANT UPDATE (status) ON org.invoices TO
  accounts`.
- Every view starts `CREATE VIEW org.deal_list WITH (security_invoker = true) AS`.
  Without it the view shows everyone every row. Never make a materialized view of
  anything a person other than the admin will see.
- In a view, join other tables with `LEFT JOIN`. A person may see a deal but not its
  customer, and a plain `JOIN` would hide the deal from them.
- Grant to groups, never to `PUBLIC`. Customers who get a login of their own are part of
  `PUBLIC` too.
- A table whose key is an identity column needs nothing more for adding rows. A `serial`
  key also needs `GRANT USAGE ON SEQUENCE` on its sequence.

## Fields some people may not see

Grant the columns everyone may read, and the whole table to the group that sees the rest:

```sql
GRANT SELECT (id, name, team, phone) ON org.employees TO staff;
GRANT SELECT ON org.employees TO hr;
```

Blank leaves out of a list every column the person cannot read. A view that names a
hidden field cannot be read at all by people who may not see that field. So keep such a
field out of the lists and sheets everyone opens, and give it a list or a sheet of its
own, open only to the group that may see it.

## Which rows a person sees

Turn the table's rules on, then write one rule for each way a person gets to rows:

```sql
ALTER TABLE org.deals ENABLE ROW LEVEL SECURITY;
CREATE POLICY deals_seen ON org.deals FOR SELECT TO sales
    USING (owner IN (SELECT rolname FROM pg_roles
                      WHERE pg_has_role(current_user, oid, 'MEMBER')));
CREATE POLICY deals_added ON org.deals FOR INSERT TO sales
    WITH CHECK (owner = current_user);
CREATE POLICY deals_changed ON org.deals FOR UPDATE TO sales
    USING (owner = current_user) WITH CHECK (owner = current_user);
```

- `current_user` is the person asking. The first rule lets them see their own rows, their
  groups' rows and the rows of everyone under them. Write a rule that names people or
  groups in this form: `... IN (SELECT rolname FROM pg_roles WHERE pg_has_role(...))`.
  Written per row, as `pg_has_role(current_user, owner, 'MEMBER')`, it fails as soon as
  a name on a row is no longer a login, and it is slower.
- The column that says whose a row is gets `DEFAULT current_user`, so a new row is the
  person's own.
- A table with its rules on and no rule for a person shows them nothing. The admin passes
  every rule.
- A rule for one person: `CREATE POLICY deals_cover ON org.deals FOR SELECT TO sam USING
  (owner = 'kim' AND current_date <= '2027-01-05')`.
- Rules add up: a person may use a row when any rule lets them. A rule that must hold
  whatever the others say is `AS RESTRICTIVE`. A restrictive rule for updates that judges
  the row as it was also needs `WITH CHECK (true)`, or it judges the row as it becomes
  as well. Paid is final, and paying still works:

  ```sql
  CREATE POLICY paid_is_final ON org.invoices AS RESTRICTIVE FOR UPDATE
      USING (status <> 'Paid') WITH CHECK (true);
  ```

- A record that belongs to another follows it: a customer is seen by whoever sees one of
  its deals, with `USING (EXISTS (SELECT 1 FROM org.deals d WHERE d.customer_id =
  customers.id))`. The inner read runs under the deals' own rules.
- Never let two tables' rules read each other. Postgres stops with "infinite recursion
  detected". Copy the value one rule needs onto the row with a trigger instead.
- A rule that takes rows away from people who see them now, their own records most of
  all, is said on the card in plain words, and the card gets `"look": true`.

## When a rule says no

- An update or a delete that a rule does not allow changes nothing and gives no error.
- A person cannot change a row into one they would no longer see, so handing a record to
  someone else is an action (the guide on `actions`) whose function runs with the
  workspace's rights and checks for itself who may use it. Inside such a function
  `current_user` is `org`, and the person asking is
  `coalesce(nullif(current_setting('role'), 'none'), session_user)`.
- A function that runs with the workspace's rights is `SECURITY DEFINER`, owned by `org`,
  with `SET search_path = org, pg_temp`. Use one for what follows from a change, too: when
  a won deal makes an invoice, the trigger's function runs that way. The rules decide who
  may make the change, not what follows from it.

## Who sees WhatsApp

The tables in the schema `whatsapp` are there when the business uses WhatsApp. Blank fills
them, so never change what is in them or how they are made, but who sees them is decided
here as for any other table. Whoever sees a number sees its chats, messages, calls and
campaigns, so one rule on `whatsapp.numbers` is enough. This lets sales read and answer the
chats of one number:

```sql
-- up
GRANT SELECT ON ALL TABLES IN SCHEMA whatsapp TO sales;
GRANT INSERT ON whatsapp.messages TO sales;
GRANT UPDATE ON whatsapp.chats TO sales;
CREATE POLICY sales_sees ON whatsapp.numbers FOR SELECT TO sales
    USING (phone = '+919000000001');
-- down
DROP POLICY sales_sees ON whatsapp.numbers;
REVOKE ALL ON ALL TABLES IN SCHEMA whatsapp FROM sales;
```

- Name the number by its `phone`. Its name can be changed by anybody who may change numbers.
  Every number: `USING (true)`.
- `SELECT` alone lets them look. `INSERT` on `messages` lets them write to customers, and
  the other rights work the same way: on `campaigns` for offers to many people, on
  `templates` for templates, on `numbers` for the numbers themselves, and on `accounts` for
  what holds for all numbers, such as what Meta may change in offers.
- What they may do there, you may do for them with `whatsapp_do`, and nothing more.
- A check for somebody in sales: `SELECT number, count(*) FROM whatsapp.chats GROUP BY
  number`. It gives one number, and is refused for somebody outside.

## Pages, sheets, actions and facts

- New functions start closed. Grant each page, sheet, action and fact rule to the groups
  that use it: `GRANT EXECUTE ON FUNCTION org.overview() TO sales`.
- They run with the rights of whoever uses them, so a page shows each person their own
  share of the figures.
- A figure people may see though they may not read the rows behind it, such as the team's
  total against its target, comes from a function that runs with the workspace's rights,
  granted only to those who may see it. It returns the figure, never the rows.
- A sheet that reads a field a person may not read fails for them. Keep such fields on a
  sheet of their own, as with lists.

## Someone who adds people to a group

```sql
GRANT sales TO hana WITH ADMIN TRUE, INHERIT FALSE, SET FALSE;
```

Hana may then add people to sales and take them out, by asking you, and she approves that
herself. She does not see what sales sees.

## Customers and auditors

- A customer who logs in to see their own records is a login in a group such as `portal`,
  with a table that says which customer each login belongs to, and rules that read it:
  `USING (customer_id IN (SELECT customer_id FROM org.customer_logins WHERE login =
  current_user))`. Give them no other group, and never `ai` unless the admin asks.
- Someone who checks the books sees every row and changes nothing. Once they have a login:

  ```sql
  ALTER ROLE zoe BYPASSRLS;
  GRANT SELECT ON ALL TABLES IN SCHEMA org TO zoe;
  ALTER DEFAULT PRIVILEGES FOR ROLE org IN SCHEMA org GRANT SELECT ON TABLES TO zoe;
  ```

## Try it as each person

A change about who sees what is right when each person sees and may do what was asked,
and nothing more. Before you propose one, try it with `checks`: each check is a person and
one query, run as that person after the change and its rows, then thrown away. Check
every person the change touches, and one who should see nothing:

```json
"checks": [
  {"as": "priya", "sql": "SELECT count(*) AS deals FROM org.deals"},
  {"as": "anita", "sql": "SELECT count(*) AS deals FROM org.deals"},
  {"as": "bo", "sql": "UPDATE org.invoices SET status = 'Paid' WHERE id = 1 RETURNING id"}
]
```

A check is one `SELECT`, or one `INSERT`, `UPDATE` or `DELETE` with `RETURNING`. One that
writes gives its rows when the write was allowed, no rows when a rule stopped it, and the
refusal when Postgres refused it. Nothing a check does is kept, and no check sees
another's.

Put what the checks showed on the card, one line for each person, in plain words: `"name":
"Priya"`, `"detail": "Sees her own 3 deals"`. When a check shows something nobody asked
for, change the scripts and try again before you propose.

To see how things stand for someone now, with no change, give `read` their login in `as`.
