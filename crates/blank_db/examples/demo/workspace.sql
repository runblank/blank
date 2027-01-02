-- A sample workspace for trying Blank: a small roofing and repairs firm.
CREATE TABLE org.customers (
    id   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL UNIQUE
);

-- The firm sells in three ways, each with its own run of leads.
CREATE TYPE org.process AS ENUM ('Commercial', 'Repairs', 'Renewals');

CREATE TABLE org.leads (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    customer_id  bigint NOT NULL REFERENCES org.customers (id),
    process      org.process NOT NULL DEFAULT 'Repairs',
    stage        text NOT NULL DEFAULT 'New',
    next_step    text,
    last_contact date,
    value        numeric(12,2)
);

CREATE TABLE org.jobs (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    customer_id bigint NOT NULL REFERENCES org.customers (id),
    title       text NOT NULL,
    owner       text,
    price       numeric(12,2),
    starts_on   timestamptz,
    ends_on     timestamptz,
    after_job_id bigint REFERENCES org.jobs (id) ON DELETE SET NULL,
    finished_on date,
    promised    text[] NOT NULL DEFAULT '{}'
);

CREATE SEQUENCE org.invoice_numbers START 1036;

CREATE TABLE org.invoices (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    number      integer NOT NULL UNIQUE DEFAULT nextval('org.invoice_numbers'),
    customer_id bigint NOT NULL REFERENCES org.customers (id),
    job_id      bigint REFERENCES org.jobs (id),
    amount      numeric(12,2) NOT NULL,
    status      text NOT NULL DEFAULT 'Sent' CHECK (status IN ('Sent', 'Paid')),
    due         date,
    paid_on     date
);

-- What the firm buys and what it last paid. There are many of these: every material comes
-- in each colour and each line.
CREATE TABLE org.materials (
    id       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name     text NOT NULL UNIQUE,
    supplier text NOT NULL,
    unit     text NOT NULL,
    in_stock integer NOT NULL DEFAULT 0,
    price    numeric(12,2) NOT NULL
);

-- The indexes the lists, their views and the Overview page read by.
CREATE INDEX leads_by_list_order ON org.leads (last_contact DESC NULLS LAST, id);
CREATE INDEX leads_customer_idx ON org.leads (customer_id);
CREATE INDEX leads_process_idx ON org.leads (process);
CREATE INDEX jobs_by_list_order ON org.jobs
    ((coalesce(finished_on, (starts_on AT TIME ZONE 'UTC')::date)) DESC NULLS LAST, id DESC);
CREATE INDEX jobs_customer_idx ON org.jobs (customer_id);
CREATE INDEX jobs_after_job_idx ON org.jobs (after_job_id);
CREATE INDEX jobs_owner_idx ON org.jobs (owner);
CREATE INDEX jobs_starts_idx ON org.jobs (starts_on);
CREATE INDEX invoices_customer_idx ON org.invoices (customer_id);
CREATE INDEX invoices_job_idx ON org.invoices (job_id);
CREATE INDEX invoices_status_idx ON org.invoices (status);
CREATE INDEX invoices_due_idx ON org.invoices (due, number);
CREATE INDEX invoices_status_due_idx ON org.invoices (status, due, number);
CREATE INDEX invoices_status_number_idx ON org.invoices (status, number);

-- The lists the sidebar shows. A column named in "links" as a key is not shown: it tells
-- which sheet a name in that row opens. Nor is the column named as "scope": it splits the
-- list by process, and the processes are offered beside the list's title. "aside" names
-- the function that says one line beside the list's title.
CREATE VIEW org.lead_list AS
SELECT c.name AS "Customer", l.stage AS "Stage", l.next_step AS "Next step",
       l.last_contact AS "Last contact", l.value AS "Value", l.process AS "Process",
       l.customer_id AS customer_id
  FROM org.leads l JOIN org.customers c ON c.id = l.customer_id
 ORDER BY l.last_contact DESC NULLS LAST, l.id;
COMMENT ON VIEW org.lead_list IS
    '{"list": {"name": "Leads", "order": 1, "scope": "Process", "aside": "lead_aside",
               "formats": {"Value": "FM$999,999,990"},
               "links": {"Customer": {"sheet": "customer", "key": "customer_id"}}}}';

CREATE VIEW org.job_list AS
SELECT j.title AS "Job", c.name AS "Customer", j.owner AS "Owner", j.starts_on AS "Starts",
       j.ends_on AS "Ends", j.finished_on AS "Finished", j.price AS "Price",
       j.after_job_id AS after_job_id,
       j.id AS job_id, j.customer_id AS customer_id
  FROM org.jobs j JOIN org.customers c ON c.id = j.customer_id
 ORDER BY coalesce(j.finished_on, (j.starts_on AT TIME ZONE 'UTC')::date) DESC NULLS LAST, j.id DESC;
COMMENT ON VIEW org.job_list IS
    '{"list": {"name": "Jobs", "order": 2, "formats": {"Price": "FM$999,999,990"},
               "show_as": {"board": {"by": "Owner", "name": "Job", "detail": "Customer",
                                     "amount": "Price"},
                           "calendar": {"day": "Starts", "end": "Ends", "name": "Job",
                                        "detail": "Customer"},
                           "timeline": {"start": "Starts", "end": "Ends", "name": "Job",
                                        "detail": "Customer", "after": "after_job_id"}},
               "links": {"Job": {"sheet": "job", "key": "job_id"},
                         "Customer": {"sheet": "customer", "key": "customer_id"}},
               "rows": {"table": "jobs", "key": {"id": "job_id"}},
               "edit": {"Job": "title",
                        "Customer": {"column": "customer_id", "label": "name"},
                        "Owner": {"column": "owner", "choices": ["Sarah", "Dev"]},
                        "Starts": "starts_on",
                        "Ends": "ends_on",
                        "Finished": "finished_on",
                        "Price": {"column": "price", "as": "money"},
                        "after_job_id": "after_job_id"},
               "add": true, "delete": true}}';

CREATE VIEW org.invoice_list AS
SELECT i.number::text AS "Invoice", c.name AS "Customer", i.status AS "Status", i.due AS "Due",
       i.paid_on AS "Paid", i.amount AS "Amount", i.id AS invoice_id, i.customer_id AS customer_id
  FROM org.invoices i JOIN org.customers c ON c.id = i.customer_id
 ORDER BY i.number DESC;
COMMENT ON VIEW org.invoice_list IS
    '{"list": {"name": "Invoices", "order": 3, "formats": {"Amount": "FM$999,999,990"},
               "links": {"Invoice": {"sheet": "invoice", "key": "invoice_id"},
                         "Customer": {"sheet": "customer", "key": "customer_id"}}}}';

CREATE VIEW org.material_list AS
SELECT m.name AS "Material", m.supplier AS "Supplier", m.unit AS "Unit",
       m.in_stock AS "In stock", m.price AS "Price"
  FROM org.materials m
 ORDER BY m.name;
COMMENT ON VIEW org.material_list IS
    '{"list": {"name": "Materials", "order": 4, "formats": {"Price": "FM$999,990.00"}}}';

-- Money the way this firm writes it.
CREATE FUNCTION org.money(amount numeric) RETURNS text LANGUAGE sql IMMUTABLE AS $f$
    SELECT to_char(amount, 'FM$999,999,990')
$f$;

-- What the leads that are still open are worth: all of them, or those of one process.
-- The Leads list says it beside its title.
CREATE FUNCTION org.lead_aside(scope text) RETURNS text LANGUAGE sql STABLE AS $f$
    SELECT org.money(coalesce(sum(l.value), 0)) || ' open'
      FROM org.leads l
     WHERE l.stage NOT IN ('Signed', 'Deposit paid')
       AND (scope IS NULL OR l.process::text = scope)
$f$;

-- A row that says nothing was prepared, and why.
CREATE FUNCTION org.held(name text, meta text, why text) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $f$
    SELECT jsonb_build_object('held', true,
                              'card', jsonb_build_object('name', name, 'meta', meta, 'plan', why))
$f$;

-- Which sheet a row on Today is about.
CREATE FUNCTION org.about_customer(id bigint) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $f$
    SELECT jsonb_build_object('sheet', 'customer', 'key', id::text)
$f$;

-- A customer signed a quote: open the job, send the invoice, move the lead on.
CREATE FUNCTION org.on_quote_signed(fact jsonb) RETURNS SETOF jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    c       org.customers;
    lead    org.leads;
    amount  numeric := (fact->>'amount')::numeric;
    starts  date := (fact->>'starts_on')::date;
    day     text := to_char((fact->>'starts_on')::date, 'Mon FMDD');
    changes jsonb;
BEGIN
    SELECT * INTO c FROM org.customers WHERE name = fact->>'customer';
    IF NOT FOUND THEN
        RETURN NEXT org.held(fact->>'customer', 'Quote signed',
                             'There is no customer with this name yet, so nothing was prepared.');
        RETURN;
    END IF;
    changes := jsonb_build_array(
        jsonb_build_object('op', 'insert', 'table', 'jobs', 'as', 'job', 'row', jsonb_build_object(
            'customer_id', c.id, 'title', fact->>'title', 'owner', fact->>'owner', 'price', amount,
            'starts_on', starts, 'promised', coalesce(fact->'promised', '[]'::jsonb))),
        jsonb_build_object('op', 'insert', 'table', 'invoices', 'row', jsonb_build_object(
            'customer_id', c.id, 'job_id', jsonb_build_object('$ref', 'job.id'),
            'amount', amount, 'due', starts)));
    SELECT l.* INTO lead FROM org.leads l WHERE l.customer_id = c.id ORDER BY l.id DESC LIMIT 1;
    IF FOUND THEN
        changes := changes || jsonb_build_array(jsonb_build_object(
            'op', 'update', 'table', 'leads', 'key', jsonb_build_object('id', lead.id),
            'set', jsonb_build_object('stage', 'Signed', 'next_step', 'Start job on ' || day,
                                      'last_contact', current_date)));
    END IF;
    RETURN NEXT jsonb_build_object(
        'card', jsonb_build_object(
            'about', org.about_customer(c.id),
            'name', c.name, 'meta', 'Quote signed', 'amount', org.money(amount),
            'plan', format('Start the job on %s with %s. Send an invoice for %s.',
                           day, fact->>'owner', org.money(amount)),
            'done', format('Job starts %s with %s. Invoice sent.', day, fact->>'owner'),
            'facts', jsonb_build_array(
                         jsonb_build_object('label', 'Starts', 'value', day),
                         jsonb_build_object('label', 'Owner', 'value', fact->>'owner'))
                     || coalesce((SELECT jsonb_agg(jsonb_build_object('label', 'Promised', 'value', p.value))
                                    FROM jsonb_array_elements_text(coalesce(fact->'promised', '[]'::jsonb)) AS p),
                                 '[]'::jsonb)
                     || jsonb_build_array(jsonb_build_object(
                            'label', 'Invoice', 'value', org.money(amount) || ', due ' || day))),
        'changes', changes);
END $f$;

-- A deposit arrived: mark its invoice paid and open the job it was for.
CREATE FUNCTION org.on_deposit_received(fact jsonb) RETURNS SETOF jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    c       org.customers;
    inv     org.invoices;
    lead    org.leads;
    paid    numeric := (fact->>'amount')::numeric;
    changes jsonb;
BEGIN
    SELECT * INTO c FROM org.customers WHERE name = fact->>'customer';
    IF NOT FOUND THEN
        RETURN NEXT org.held(fact->>'customer', 'Deposit received',
                             'There is no customer with this name yet, so nothing was prepared.');
        RETURN;
    END IF;
    SELECT i.* INTO inv FROM org.invoices i
     WHERE i.customer_id = c.id AND i.status = 'Sent' AND i.amount = paid
     ORDER BY i.id LIMIT 1;
    IF NOT FOUND THEN
        RETURN NEXT org.held(c.name, 'Deposit received', format(
            'There is no open invoice of %s for this customer, so nothing was prepared.', org.money(paid)));
        RETURN;
    END IF;
    SELECT l.* INTO lead FROM org.leads l WHERE l.customer_id = c.id ORDER BY l.id DESC LIMIT 1;
    changes := jsonb_build_array(
        jsonb_build_object('op', 'update', 'table', 'invoices', 'key', jsonb_build_object('id', inv.id),
            'set', jsonb_build_object('status', 'Paid', 'paid_on', current_date),
            'expect', jsonb_build_object('status', 'Sent')),
        jsonb_build_object('op', 'insert', 'table', 'jobs', 'row', jsonb_build_object(
            'customer_id', c.id, 'title', fact->>'job', 'owner', fact->>'owner', 'price', lead.value)));
    IF lead.id IS NOT NULL THEN
        changes := changes || jsonb_build_array(jsonb_build_object(
            'op', 'update', 'table', 'leads', 'key', jsonb_build_object('id', lead.id),
            'set', jsonb_build_object('stage', 'Deposit paid', 'next_step', 'Job opened for ' || (fact->>'owner'),
                                      'last_contact', current_date)));
    END IF;
    RETURN NEXT jsonb_build_object(
        'card', jsonb_build_object(
            'about', org.about_customer(c.id),
            'name', c.name, 'meta', 'Deposit received', 'amount', org.money(paid),
            'plan', format('Mark the %s deposit as paid. Open the %s for %s.',
                           org.money(paid), fact->>'job', fact->>'owner'),
            'done', format('%s deposit marked paid. %s opened for %s.',
                           org.money(paid), fact->>'job', fact->>'owner'),
            'facts', jsonb_build_array(
                jsonb_build_object('label', 'Paid',
                                   'value', org.money(paid) || coalesce(' of ' || org.money(lead.value), '')),
                jsonb_build_object('label', 'Job', 'value', fact->>'job'),
                jsonb_build_object('label', 'Owner', 'value', fact->>'owner'))),
        'changes', changes);
END $f$;

-- A payment arrived for an invoice: mark it paid, or ask for a look when the amounts differ.
CREATE FUNCTION org.on_payment_received(fact jsonb) RETURNS SETOF jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    inv  org.invoices;
    c    org.customers;
    paid numeric := (fact->>'amount')::numeric;
BEGIN
    SELECT i.* INTO inv FROM org.invoices i WHERE i.number = (fact->>'invoice')::integer;
    IF NOT FOUND THEN
        RETURN NEXT org.held(coalesce(fact->>'customer', 'A payment'), 'Payment received',
                             format('There is no invoice %s, so nothing was prepared.', fact->>'invoice'));
        RETURN;
    END IF;
    SELECT * INTO c FROM org.customers WHERE id = inv.customer_id;
    IF inv.status = 'Paid' THEN
        RETURN NEXT org.held(c.name, 'Payment received',
                             format('Invoice %s is already marked paid, so nothing was prepared.', inv.number));
        RETURN;
    END IF;
    RETURN NEXT jsonb_build_object(
        'card', jsonb_build_object(
            'about', org.about_customer(c.id),
            'name', c.name, 'meta', 'Payment received', 'amount', org.money(paid),
            'look', paid <> inv.amount,
            'plan', CASE WHEN paid = inv.amount
                         THEN format('Mark invoice %s as paid.', inv.number)
                         ELSE format('The payment is %s but invoice %s is for %s. Approving marks it paid as it is.',
                                     org.money(paid), inv.number, org.money(inv.amount)) END,
            'done', format('Invoice %s marked paid.', inv.number),
            'facts', jsonb_build_array(
                jsonb_build_object('label', 'Invoice', 'value', inv.number::text),
                jsonb_build_object('label', 'Billed', 'value', org.money(inv.amount)),
                jsonb_build_object('label', 'Paid', 'value', org.money(paid)))),
        'changes', jsonb_build_array(jsonb_build_object(
            'op', 'update', 'table', 'invoices', 'key', jsonb_build_object('id', inv.id),
            'set', jsonb_build_object('status', 'Paid', 'paid_on', current_date),
            'expect', jsonb_build_object('status', 'Sent'))));
END $f$;

-- A customer said when they will pay: hold the reminder and say why.
CREATE FUNCTION org.on_payment_promised(fact jsonb) RETURNS SETOF jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    inv org.invoices;
    c   org.customers;
BEGIN
    SELECT i.* INTO inv FROM org.invoices i WHERE i.number = (fact->>'invoice')::integer;
    IF NOT FOUND THEN
        RETURN;
    END IF;
    SELECT * INTO c FROM org.customers WHERE id = inv.customer_id;
    RETURN NEXT jsonb_build_object('held', true, 'card', jsonb_build_object(
        'about', org.about_customer(c.id),
        'name', c.name,
        'meta', 'Reminder held until ' || to_char((fact->>'until')::date, 'Mon FMDD'),
        'plan', fact->>'note',
        'amount', org.money(inv.amount)));
END $f$;

-- Finished jobs that have no invoice yet: one row that sends them all.
CREATE FUNCTION org.on_invoices_due(fact jsonb) RETURNS SETOF jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    n       integer;
    total   numeric;
    lines   jsonb;
    changes jsonb;
BEGIN
    WITH due AS (
        SELECT j.id, j.customer_id, j.title, j.price, j.finished_on, c.name,
               row_number() OVER (ORDER BY j.finished_on DESC, j.id) AS place
          FROM org.jobs j JOIN org.customers c ON c.id = j.customer_id
         WHERE j.finished_on IS NOT NULL AND j.price IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM org.invoices i WHERE i.job_id = j.id))
    SELECT count(*), sum(d.price),
           jsonb_agg(jsonb_build_object(
                         'name', d.name,
                         'detail', d.title || ', finished ' || to_char(d.finished_on, 'Mon FMDD'),
                         'amount', org.money(d.price)) ORDER BY d.place) FILTER (WHERE d.place <= 6),
           jsonb_agg(jsonb_build_object('op', 'insert', 'table', 'invoices', 'row', jsonb_build_object(
                         'customer_id', d.customer_id, 'job_id', d.id, 'amount', d.price,
                         'due', current_date + 30)) ORDER BY d.place)
      INTO n, total, lines, changes
      FROM due d;
    IF n = 0 THEN
        RETURN;
    END IF;
    RETURN NEXT jsonb_build_object(
        'card', jsonb_strip_nulls(jsonb_build_object(
            'name', CASE WHEN n = 1 THEN '1 routine invoice' ELSE n || ' routine invoices' END,
            'meta', '0 anomalies',
            'plan', 'Each one matches a finished job. Open to check any of them.',
            'done', CASE WHEN n = 1 THEN 'Sent.' ELSE format('All %s sent.', n) END,
            'amount', org.money(total),
            'count', n,
            'lines', lines,
            'more', CASE WHEN n > 6
                         THEN format('%s more, each billed at the agreed rate for a finished job.', n - 6) END)),
        'changes', changes);
END $f$;

-- The sheets: everything about one customer, one job or one invoice. Each gets the key a
-- list or a row on Today gave, and returns NULL when there is no such thing.

-- One linked line in a sheet.
CREATE FUNCTION org.sheet_row(name text, detail text, amount text, sheet text, key text) RETURNS jsonb
LANGUAGE sql IMMUTABLE AS $f$
    SELECT jsonb_build_object('name', name, 'detail', detail, 'amount', coalesce(amount, ''),
                              'sheet', sheet, 'key', key)
$f$;

-- A day the way this firm writes it.
CREATE FUNCTION org.day(day date) RETURNS text LANGUAGE sql STABLE AS $f$
    SELECT to_char(day, CASE WHEN date_part('year', day) = date_part('year', current_date)
                             THEN 'Mon FMDD' ELSE 'Mon FMDD, YYYY' END)
$f$;

CREATE FUNCTION org.sheet_customer(key text) RETURNS jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    c       org.customers;
    lead    org.leads;
    balance numeric;
    jobs    jsonb;
    bills   jsonb;
BEGIN
    SELECT * INTO c FROM org.customers WHERE id::text = key;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    SELECT l.* INTO lead FROM org.leads l WHERE l.customer_id = c.id ORDER BY l.id DESC LIMIT 1;
    SELECT sum(i.amount) INTO balance FROM org.invoices i WHERE i.customer_id = c.id AND i.status = 'Sent';
    SELECT jsonb_agg(org.sheet_row(
                         j.title,
                         CASE WHEN j.finished_on IS NOT NULL THEN 'Finished ' || org.day(j.finished_on)
                              WHEN j.starts_on IS NOT NULL THEN 'Starts ' || org.day(j.starts_on::date)
                              ELSE 'Not scheduled' END || coalesce(', ' || j.owner, ''),
                         org.money(j.price), 'job', j.id::text)
                     ORDER BY coalesce(j.finished_on, j.starts_on::date) DESC NULLS LAST, j.id DESC)
      INTO jobs FROM org.jobs j WHERE j.customer_id = c.id;
    SELECT jsonb_agg(org.sheet_row(
                         i.number::text,
                         CASE WHEN i.status = 'Paid' THEN 'Paid ' || org.day(i.paid_on)
                              WHEN i.due = current_date - 1 THEN '1 day overdue'
                              WHEN i.due < current_date THEN (current_date - i.due) || ' days overdue'
                              ELSE 'Due ' || org.day(i.due) END,
                         org.money(i.amount), 'invoice', i.id::text)
                     ORDER BY i.number DESC)
      INTO bills FROM org.invoices i WHERE i.customer_id = c.id;
    RETURN jsonb_build_object(
        'title', c.name,
        'sub', CASE coalesce(jsonb_array_length(jobs), 0)
                    WHEN 0 THEN 'Customer, no jobs yet'
                    WHEN 1 THEN 'Customer, 1 job'
                    ELSE 'Customer, ' || jsonb_array_length(jobs) || ' jobs' END,
        'fields', (SELECT coalesce(jsonb_agg(jsonb_build_object('label', f.label, 'value', f.value)
                                             ORDER BY f.place), '[]'::jsonb)
                     FROM (VALUES (1, 'Stage', lead.stage),
                                  (2, 'Next step', lead.next_step),
                                  (3, 'Last contact', org.day(lead.last_contact)),
                                  (4, 'Quoted', org.money(lead.value)),
                                  (5, 'Open balance', org.money(coalesce(balance, 0)))
                          ) AS f(place, label, value)
                    WHERE f.value IS NOT NULL),
        'groups', jsonb_build_array(
            jsonb_build_object('name', 'Jobs', 'rows', coalesce(jobs, '[]'::jsonb)),
            jsonb_build_object('name', 'Invoices', 'rows', coalesce(bills, '[]'::jsonb))));
END $f$;

CREATE FUNCTION org.sheet_job(key text) RETURNS jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    j     org.jobs;
    c     org.customers;
    bills jsonb;
BEGIN
    SELECT * INTO j FROM org.jobs WHERE id::text = key;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    SELECT * INTO c FROM org.customers WHERE id = j.customer_id;
    SELECT jsonb_agg(org.sheet_row(
                         i.number::text,
                         CASE WHEN i.status = 'Paid' THEN 'Paid ' || org.day(i.paid_on)
                              WHEN i.due = current_date - 1 THEN '1 day overdue'
                              WHEN i.due < current_date THEN (current_date - i.due) || ' days overdue'
                              ELSE 'Due ' || org.day(i.due) END,
                         org.money(i.amount), 'invoice', i.id::text)
                     ORDER BY i.number DESC)
      INTO bills FROM org.invoices i WHERE i.job_id = j.id;
    RETURN jsonb_build_object(
        'title', j.title,
        'sub', CASE WHEN j.finished_on IS NOT NULL THEN 'Job, finished ' || org.day(j.finished_on)
                    WHEN j.starts_on IS NOT NULL THEN 'Job, starts ' || org.day(j.starts_on::date)
                    ELSE 'Job, not scheduled' END,
        'row', jsonb_build_object('table', 'jobs', 'key', jsonb_build_object('id', j.id)),
        'fields', jsonb_build_array(
                      jsonb_build_object('label', 'Customer', 'value', c.name,
                                         'sheet', 'customer', 'key', c.id::text,
                                         'edit', jsonb_build_object('column', 'customer_id', 'label', 'name')),
                      jsonb_build_object('label', 'Job', 'value', j.title, 'edit', 'title'))
                  || (SELECT coalesce(jsonb_agg(jsonb_build_object(
                                                'label', f.label, 'value', f.value, 'edit', f.edit)
                                                ORDER BY f.place), '[]'::jsonb)
                        FROM (VALUES (1, 'Owner', j.owner,
                                      jsonb_build_object('column', 'owner',
                                                         'choices', jsonb_build_array('Sarah', 'Dev'))),
                                     (2, 'Starts', org.day(j.starts_on::date), to_jsonb('starts_on'::text)),
                                     (3, 'Ends', org.day(j.ends_on::date), to_jsonb('ends_on'::text)),
                                     (4, 'Finished', org.day(j.finished_on), to_jsonb('finished_on'::text)),
                                     (5, 'Price', org.money(j.price),
                                      jsonb_build_object('column', 'price', 'as', 'money')),
                                     (6, 'Promised', nullif(array_to_string(j.promised, ', '), ''),
                                      null::jsonb)
                             ) AS f(place, label, value, edit)
                       WHERE f.value IS NOT NULL),
        'groups', jsonb_build_array(
            jsonb_build_object('name', 'Invoices', 'rows', coalesce(bills, '[]'::jsonb))));
END $f$;

CREATE FUNCTION org.sheet_invoice(key text) RETURNS jsonb LANGUAGE plpgsql STABLE AS $f$
DECLARE
    i org.invoices;
    c org.customers;
    j org.jobs;
BEGIN
    SELECT * INTO i FROM org.invoices WHERE id::text = key;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    SELECT * INTO c FROM org.customers WHERE id = i.customer_id;
    SELECT * INTO j FROM org.jobs WHERE id = i.job_id;
    RETURN jsonb_build_object(
        'title', 'Invoice ' || i.number,
        'sub', CASE WHEN i.status = 'Paid' THEN 'Paid ' || org.day(i.paid_on)
                    WHEN i.due = current_date - 1 THEN 'Sent, 1 day overdue'
                    WHEN i.due < current_date THEN 'Sent, ' || (current_date - i.due) || ' days overdue'
                    ELSE 'Sent, due ' || org.day(i.due) END,
        'fields', jsonb_build_array(jsonb_build_object(
                      'label', 'Customer', 'value', c.name, 'sheet', 'customer', 'key', c.id::text))
                  || CASE WHEN j.id IS NULL THEN '[]'::jsonb
                          ELSE jsonb_build_array(jsonb_build_object(
                                   'label', 'Job', 'value', j.title, 'sheet', 'job', 'key', j.id::text)) END
                  || (SELECT coalesce(jsonb_agg(jsonb_build_object('label', f.label, 'value', f.value)
                                                ORDER BY f.place), '[]'::jsonb)
                        FROM (VALUES (1, 'Amount', org.money(i.amount)),
                                     (2, 'Due', org.day(i.due)),
                                     (3, 'Paid', org.day(i.paid_on))
                             ) AS f(place, label, value)
                       WHERE f.value IS NOT NULL),
        'groups', '[]'::jsonb);
END $f$;

-- An action a page offers: mark the first invoice still sent as paid.
CREATE FUNCTION org.act_mark_paid(key text, input jsonb) RETURNS jsonb
LANGUAGE plpgsql STABLE AS $f$
DECLARE
    inv org.invoices;
BEGIN
    SELECT * INTO inv FROM org.invoices i
     WHERE i.status = 'Sent'
     ORDER BY i.number
     LIMIT 1;
    IF NOT FOUND THEN
        RETURN jsonb_build_object('refused', 'There is no unpaid invoice.');
    END IF;
    RETURN jsonb_build_object(
        'changes', jsonb_build_array(jsonb_build_object(
            'op', 'update', 'table', 'invoices', 'key', jsonb_build_object('id', inv.id),
            'set', jsonb_build_object('status', 'Paid', 'paid_on', current_date))),
        'said', format('Invoice %s marked as paid.', inv.number));
END $f$;

-- The Overview page: what needs doing, as figures, a board, a calendar and an action.
CREATE FUNCTION org.page_overview() RETURNS jsonb LANGUAGE sql STABLE AS $f$
WITH invoice_rollup AS MATERIALIZED (
    SELECT customer_id,
           grouping(customer_id) AS all_customers,
           count(*) FILTER (WHERE status = 'Paid') AS paid,
           count(*) FILTER (WHERE status = 'Sent') AS sent,
           sum(amount) AS billed
      FROM org.invoices
     GROUP BY GROUPING SETS ((customer_id), ())
),
status AS (
    SELECT paid, sent FROM invoice_rollup WHERE all_customers = 1
),
invoice_jobs AS MATERIALIZED (
    SELECT job_id,
           bool_or(status = 'Paid') AS paid,
           true AS invoiced
      FROM org.invoices
     WHERE job_id IS NOT NULL
     GROUP BY job_id
),
months AS (
    SELECT 1 AS period, d::date AS month
      FROM generate_series(date_trunc('quarter', current_date),
                           date_trunc('quarter', current_date) + interval '2 months',
                           interval '1 month') AS d
    UNION ALL
    SELECT 2, d::date
      FROM generate_series(date_trunc('year', current_date),
                           date_trunc('year', current_date) + interval '11 months',
                           interval '1 month') AS d),
job_months AS (
    SELECT date_trunc('month', j.starts_on)::date AS month,
           count(*) FILTER (WHERE coalesce(ij.paid, false)) AS paid,
           count(*) FILTER (WHERE NOT coalesce(ij.paid, false) AND coalesce(ij.invoiced, false)) AS unpaid,
           count(*) FILTER (WHERE NOT coalesce(ij.invoiced, false)) AS not_invoiced
      FROM org.jobs j
      LEFT JOIN invoice_jobs ij ON ij.job_id = j.id
     WHERE j.starts_on IS NOT NULL
     GROUP BY 1),
monthly AS (
    SELECT m.period, m.month,
           coalesce(jm.paid, 0) AS paid,
           coalesce(jm.unpaid, 0) AS unpaid,
           coalesce(jm.not_invoiced, 0) AS not_invoiced
      FROM months m
      LEFT JOIN job_months jm ON jm.month = m.month),
periods AS (
    SELECT period,
           CASE period WHEN 1 THEN 'This quarter' ELSE 'This year' END AS name,
           jsonb_agg(to_char(month, 'Mon') ORDER BY month) AS labels,
           jsonb_agg(paid ORDER BY month) AS paid,
           jsonb_agg(unpaid ORDER BY month) AS unpaid,
           jsonb_agg(not_invoiced ORDER BY month) AS not_invoiced,
           jsonb_agg(jsonb_build_object(
               'list', 'job_list',
               'filters', jsonb_build_array(jsonb_build_object(
                   'column', 'Starts',
                   'from', month::text,
                   'to', (month + interval '1 month' - interval '1 microsecond')::text)))
               ORDER BY month) AS opens_each
      FROM monthly
     GROUP BY period),
due_months AS (
    SELECT d::date AS month
      FROM generate_series(date_trunc('month', current_date),
                           date_trunc('month', current_date) + interval '2 months',
                           interval '1 month') AS d),
due_by_month AS (
    SELECT m.month, coalesce(sum(i.amount), 0) AS due
      FROM due_months m
      LEFT JOIN org.invoices i
        ON i.due >= m.month AND i.due < (m.month + interval '1 month')::date
     GROUP BY m.month),
billed AS (
    SELECT c.name, r.billed AS total
      FROM invoice_rollup r JOIN org.customers c ON c.id = r.customer_id
     WHERE r.all_customers = 0
     ORDER BY r.billed DESC, c.name
     LIMIT 5)
    SELECT jsonb_build_object('rows', jsonb_build_array(
        jsonb_build_array(
            jsonb_build_object('kind', 'action',
                               'label', 'Mark a sent invoice paid', 'act', 'mark_paid'),
            jsonb_build_object('kind', 'number', 'label', 'Open invoices',
                               'value', (SELECT sent::text FROM status),
                               'note', 'waiting for payment'),
            jsonb_build_object('kind', 'rows', 'title', 'Due soon', 'rows',
                coalesce((SELECT jsonb_agg(jsonb_build_object(
                                 'name', 'Invoice ' || i.number, 'detail', c.name,
                                 'amount', org.money(i.amount), 'sheet', 'invoice',
                                 'key', i.id::text) ORDER BY i.due, i.number)
                            FROM (SELECT * FROM org.invoices
                                   WHERE status = 'Sent' AND due IS NOT NULL
                                   ORDER BY due, number LIMIT 4) i
                            JOIN org.customers c ON c.id = i.customer_id), '[]'::jsonb)),
            jsonb_build_object('kind', 'chart', 'shape', 'ring',
                               'title', 'Invoices by status',
                               'labels', jsonb_build_array('Paid', 'Sent'),
                               'series', jsonb_build_array(jsonb_build_object(
                                   'name', 'Invoices',
                                   'values', jsonb_build_array(
                                       (SELECT paid FROM status),
                                       (SELECT sent FROM status)))),
                               'colors', jsonb_build_array('green', 'amber'),
                               'opens_each', jsonb_build_array(
                                   jsonb_build_object('list', 'invoice_list', 'filters',
                                       jsonb_build_array(jsonb_build_object(
                                           'column', 'Status', 'keep', jsonb_build_array('Paid')))),
                                   jsonb_build_object('list', 'invoice_list', 'filters',
                                       jsonb_build_array(jsonb_build_object(
                                           'column', 'Status', 'keep', jsonb_build_array('Sent'))))),
                               'height', 160)),
        jsonb_build_array(
            jsonb_build_object('kind', 'board', 'title', 'Invoices by status',
                'height', 340,
                'columns', jsonb_build_array(
                    jsonb_build_object('name', 'Sent', 'value', 'Sent', 'cards',
                        coalesce((SELECT jsonb_agg(jsonb_build_object(
                                         'name', 'Invoice ' || i.number, 'detail', c.name,
                                         'amount', org.money(i.amount), 'sheet', 'invoice',
                                         'key', i.id::text, 'row', jsonb_build_object('id', i.id))
                                         ORDER BY i.number)
                                    FROM (SELECT * FROM org.invoices
                                           WHERE status = 'Sent' ORDER BY number LIMIT 4) i
                                    JOIN org.customers c ON c.id = i.customer_id), '[]'::jsonb)),
                    jsonb_build_object('name', 'Paid', 'value', 'Paid', 'cards',
                        coalesce((SELECT jsonb_agg(jsonb_build_object(
                                         'name', 'Invoice ' || i.number, 'detail', c.name,
                                         'amount', org.money(i.amount), 'sheet', 'invoice',
                                         'key', i.id::text, 'row', jsonb_build_object('id', i.id))
                                         ORDER BY i.number)
                                    FROM (SELECT * FROM org.invoices
                                           WHERE status = 'Paid' ORDER BY number LIMIT 4) i
                                    JOIN org.customers c ON c.id = i.customer_id), '[]'::jsonb))),
                'move', jsonb_build_object('table', 'invoices', 'column', 'status')),
            jsonb_build_object('kind', 'chart', 'shape', 'bar',
                'title', 'Jobs started by month', 'format', 'FM999,990',
                'stacked', true, 'height', 160,
                'periods', (SELECT jsonb_agg(jsonb_build_object(
                    'name', name, 'labels', labels,
                    'series', jsonb_build_array(
                        jsonb_build_object('name', 'Paid', 'values', paid,
                                           'color', 'green'),
                        jsonb_build_object('name', 'Invoiced, unpaid', 'values', unpaid,
                                           'color', 'amber'),
                        jsonb_build_object('name', 'Not invoiced', 'values', not_invoiced,
                                           'color', 'grey')),
                    'opens_each', opens_each) ORDER BY period) FROM periods))),
        jsonb_build_array(
            jsonb_build_object('kind', 'chart', 'shape', 'line',
                'title', 'Money due by month', 'format', 'FM$999,999,990',
                'labels', (SELECT jsonb_agg(to_char(month, 'Mon') ORDER BY month)
                             FROM due_by_month),
                'series', jsonb_build_array(jsonb_build_object(
                    'name', 'Due',
                    'values', (SELECT jsonb_agg(due ORDER BY month) FROM due_by_month))),
                'target', jsonb_build_object('value', 20000, 'label', 'Goal'),
                'height', 160),
            jsonb_build_object('kind', 'chart', 'shape', 'bar',
                'title', 'Largest customers by amount billed',
                'format', 'FM$999,999,990', 'sideways', true,
                'height', (SELECT count(*) * 28 FROM billed),
                'labels', (SELECT jsonb_agg(name ORDER BY total DESC, name) FROM billed),
                'series', jsonb_build_array(jsonb_build_object(
                    'name', 'Billed',
                    'values', (SELECT jsonb_agg(total ORDER BY total DESC, name) FROM billed))),
                'opens_each', (SELECT jsonb_agg(jsonb_build_object(
                    'list', 'invoice_list',
                    'filters', jsonb_build_array(jsonb_build_object(
                        'column', 'Customer', 'keep', jsonb_build_array(name))))
                    ORDER BY total DESC, name) FROM billed)),
            jsonb_build_object('kind', 'calendar', 'title', 'Due dates', 'items',
                coalesce((SELECT jsonb_agg(jsonb_build_object(
                                 'day', i.due::text, 'name', 'Invoice ' || i.number,
                                 'detail', c.name || ', ' || org.money(i.amount),
                                 'sheet', 'invoice', 'key', i.id::text)
                                 ORDER BY i.due, i.number)
                            FROM (SELECT * FROM org.invoices
                                   WHERE due IS NOT NULL ORDER BY due, number LIMIT 8) i
                            JOIN org.customers c ON c.id = i.customer_id), '[]'::jsonb)))
    ))
$f$;

COMMENT ON FUNCTION org.page_overview() IS '{"page": {"name": "Overview", "order": 1}}';
