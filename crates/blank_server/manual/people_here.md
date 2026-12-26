## Adding a person

Adding someone is a change to the structure. Up makes the login and puts it in its
groups. Down drops it again:

```sql
-- up
CREATE ROLE priya LOGIN;
COMMENT ON ROLE priya IS 'Priya Shah';
GRANT sales, ai TO priya;
-- down
DROP ROLE priya;
```

- The login is the person's first name in lower case: letters, digits and `_`, such as
  `priya` or `priya_s`. The comment is their full name, the way Blank shows it.
- Make no password. Blank makes one when the person opens the workspace.
- Someone who stops on a set day: `CREATE ROLE fay LOGIN VALID UNTIL '2027-03-31'`.
- A group is made the same way without `LOGIN`: `CREATE ROLE sales`.
- Before the down script drops a login or a group, it takes back what was granted to it
  by name and drops the rules made for it alone. Group memberships go with the login.

## Someone who leaves

Never drop a person who has worked here: their name stays on their rows and in the
history. In one change:

- `ALTER ROLE ravi NOLOGIN`, and end what they still have open with `SELECT
  pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'ravi'`.
- Put the people under them under their own manager, so nobody loses sight of their team:
  `GRANT priya TO meera WITH INHERIT FALSE, SET FALSE`.
- Hand their open records to whoever takes over, with row changes in `rows`.
