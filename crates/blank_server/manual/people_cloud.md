## Adding a person

This workspace runs on Blank Cloud. The admin invites people in Settings, under People, and
Blank makes each of them a login there and then. Everybody who opens this workspace is
invited there, a customer or an accountant too. Never make, rename or drop a person's login,
and never take its `LOGIN` away: the invitation and the seat the admin pays for are kept in
Settings, and your change would not reach them.

Who is here, and which login is whose:

```sql
SELECT login, name, email, state FROM blank.people()
```

- `state` is `owner`, `invited` (not signed in yet), `here` or `left`. The name is empty until
  they have signed in. Only the admin may read this; for anyone else Postgres refuses.
- A login comes from the email address and may not look like the name. Read it here before you
  write it into a grant or a rule. When two people could be meant, say which one you took, with
  their email.
- Somebody who is `invited` can be set up at once. What you give them is there when they first
  sign in.
- When the admin names somebody who is not on this list, prepare nothing for them. Say that the
  admin invites them in Settings, under People, and that you can set them up after that.

Setting a person up is a change to the structure. Up puts their login in its groups, and down
takes it out again:

```sql
-- up
GRANT sales, ai TO jo;
-- down
REVOKE sales, ai FROM jo;
```

- A group is a role without a login: `CREATE ROLE sales`.
- Before the down script drops a group, it takes back what was granted to it by name and drops
  the rules made for it alone.

## Someone who leaves

The admin takes a person off in Settings, under People. Their login is closed there and then.
Their name stays on their rows and in the history, so never drop the login, also not later.

When the admin asks you to take somebody off, say that they do it in Settings, under People.
What is left for you, when the admin wants it, goes in one change:

- Put the people under them under their own manager, so nobody loses sight of their team:
  `GRANT priya TO meera WITH INHERIT FALSE, SET FALSE`.
- Hand their open records to whoever takes over, with row changes in `rows`.
