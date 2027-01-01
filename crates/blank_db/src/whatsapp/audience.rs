//! Who a campaign is for: people of one of the owner's own lists. Postgres works it out, as
//! the person who asks, and only the part that is shown is read.

use anyhow::Context;
use blank_core::{Filter, Json};
use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, PgConnection, Row};

use super::people::{PhoneList, phone_list, phone_lists};
use super::{Stored, WhatsAppBy, read};
use crate::finds::{filters_to_json, map_find_error};
use crate::{Database, quote_identifier};

/// One of the owner's lists that a campaign can go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppPhoneList {
    pub id: String,
    pub name: String,
    /// The column with the phone numbers.
    pub phone: String,
    /// How many different people it holds.
    pub people: u64,
}

/// Which people of a list are meant, and what leaves them out. It has no `Debug`, because of
/// the people picked by hand.
#[derive(Clone, Default)]
pub struct WhatsAppAudienceOf {
    /// The list's id.
    pub list: String,
    pub filters: Vec<Filter>,
    /// The only ones to take, by the key of their row, their name or their phone number. Empty
    /// takes everybody.
    pub only: Vec<Json>,
    pub leave_out: Vec<Json>,
    /// The name of the number it goes out from.
    pub number: String,
    /// The country of phone numbers that are written without one.
    pub home: Option<WhatsAppHome>,
    /// Set for an offer: the area codes behind +1 that aren't in the United States, where
    /// nobody gets offers.
    pub offer: Option<Vec<i32>>,
    /// The columns that have to hold something, such as the ones a message takes values from.
    pub needs: Vec<String>,
    /// The calling code of the country whose prices are known.
    pub priced: String,
}

/// How phone numbers of one country are written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppHome {
    /// Its calling code, such as `91`.
    pub code: String,
    /// How many digits stand behind it, at least and at most.
    pub least: i32,
    pub most: i32,
}

/// Who gets a campaign, and who doesn't.
#[derive(Clone, Default)]
pub struct WhatsAppAudience {
    /// How many get it.
    pub people: u64,
    /// How many of them count for what can be written to first in a day.
    pub first: u64,
    /// How many of them cost something at the known prices, and how many live elsewhere.
    pub charged: u64,
    pub elsewhere: u64,
    /// Why others don't get it, in one word, and how many.
    pub left_out: Vec<(String, u64)>,
}

/// An audience with the SQL that works it out.
struct Ready {
    of: WhatsAppAudienceOf,
    /// The names of the list's columns, in the order of `cells`.
    columns: Vec<String>,
    /// Everybody the filters leave as the table `people`. It takes the first 13 values.
    people: String,
}

impl Ready {
    /// Nothing when there is no such list, or none with phone numbers.
    async fn new(conn: &mut PgConnection, of: WhatsAppAudienceOf) -> anyhow::Result<Option<Ready>> {
        let Some(list) = phone_list(&mut *conn, of.list.clone(), String::new()).await? else {
            return Ok(None);
        };
        // A day in a message is read weeks later, so it has its year.
        let columns: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT s.name, CASE
                    WHEN s.type_id = 'date'::regtype
                        THEN format('to_char(t.%I, ''FMMonth FMDD, YYYY'')', s.name)
                    WHEN s.type_id IN ('timestamp'::regtype, 'timestamptz'::regtype)
                        THEN format('to_char(t.%I, ''FMMonth FMDD, YYYY "at" FMHH12:MI am'')',
                                    s.name)
                    ELSE blank.list_cell_expr($1, s.name) END
                 FROM blank.list_shape($1) s WHERE s.shown ORDER BY s.place"#,
        )
        .bind(&of.list)
        .fetch_all(&mut *conn)
        .await
        .context("read the columns of an audience")?;
        let (key, filtered): (String, String) = sqlx::query_as(
            "SELECT r.row_key, blank.list_filter_where($1, $2::jsonb) \
               FROM blank.list_row_sql($1) r",
        )
        .bind(&of.list)
        .bind(filters_to_json(&of.filters).to_string())
        .fetch_one(&mut *conn)
        .await
        .map_err(map_find_error)?;
        let (columns, cells): (Vec<String>, Vec<String>) = columns.into_iter().unzip();
        let people = people_sql(&list, &key, &cells.join(", "), &filtered);
        Ok(Some(Ready {
            of,
            columns,
            people,
        }))
    }

    /// Binds what the table `people` takes.
    fn bind<'q>(
        &'q self,
        query: Query<'q, Postgres, PgArguments>,
    ) -> Query<'q, Postgres, PgArguments> {
        let of = &self.of;
        let home = of.home.clone().unwrap_or_default();
        let needs = of.needs.iter().filter_map(|needed| {
            let place = self.columns.iter().position(|column| column == needed)?;
            i32::try_from(place + 1).ok()
        });
        query
            .bind(None::<String>)
            .bind(Stored(filters_to_json(&of.filters)))
            .bind(Vec::<String>::new())
            .bind(&of.number)
            .bind(of.offer.is_some())
            .bind(of.offer.clone().unwrap_or_default())
            .bind(home.code)
            .bind(home.least)
            .bind(home.most)
            .bind(needs.collect::<Vec<i32>>())
            .bind(&of.priced)
            .bind(Stored(&of.only))
            .bind(Stored(&of.leave_out))
    }
}

/// Whether a row is one of these picked by hand, by its key, its name or its phone number.
fn is_among(picked: &str) -> String {
    let of = |what: &str, kind: &str| {
        format!(
            "(SELECT {what} FROM jsonb_array_elements({picked}::jsonb) e (one) \
               WHERE jsonb_typeof(one) {kind} 'object')"
        )
    };
    format!(
        "(coalesce(key IN {}, false) OR coalesce(lower(btrim(person)) IN {}, false) \
          OR coalesce(digits IN {}, false))",
        of("one", "="),
        of("lower(btrim(one #>> '{}'))", "<>"),
        of(
            "ltrim(regexp_replace(one #>> '{}', '\\D', '', 'g'), '0')",
            "<>"
        ),
    )
}

/// Everybody the filters leave, in the order of the list, with why they don't get it. Nobody
/// gets it twice: of the rows with the same phone number, the first one that can be filled in
/// counts.
fn people_sql(list: &PhoneList, key: &str, cells: &str, filtered: &str) -> String {
    let (view, person, phone) = (
        quote_identifier(&list.view),
        quote_identifier(&list.person),
        quote_identifier(&list.phone),
    );
    let (only, left_out) = (is_among("$12"), is_among("$13"));
    format!(
        r"WITH rows AS (
            SELECT row_number() OVER () AS n, {key} AS key, t.{person}::text AS person,
                   t.{phone}::text AS written, ARRAY[{cells}]::text[] AS cells
              FROM org.{view} t{filtered}
        ), phones AS (
            SELECT r.*, CASE
                       WHEN r.written !~ '^[\s\d+().-]+$' THEN NULL
                       WHEN r.written ~ '^\s*(\+|00)' THEN d.digits
                       WHEN length(d.digits) BETWEEN $8 AND $9 THEN $7 || d.digits
                       WHEN starts_with(d.digits, $7)
                        AND length(d.digits) - length($7) BETWEEN $8 AND $9 THEN d.digits
                   END AS phone
              FROM rows r CROSS JOIN LATERAL
                   (SELECT ltrim(regexp_replace(r.written, '\D', '', 'g'), '0') AS digits) d
        ), whole AS (
            SELECT p.*, CASE WHEN length(p.phone) BETWEEN 7 AND 15 THEN p.phone END AS digits,
                   EXISTS (SELECT 1 FROM unnest($10::int[]) needed (place)
                            WHERE coalesce(btrim(p.cells[needed.place]), '') = '') AS empty
              FROM phones p
        ), picked AS (
            SELECT w.*, jsonb_array_length($12::jsonb) > 0 AND NOT {only} OR {left_out} AS unticked
              FROM whole w
        ), chats AS (
            SELECT c.phone, bool_or(c.number = $4 AND c.blocked_at IS NOT NULL) AS blocked,
                   bool_or(c.offers_stopped_at IS NOT NULL) AS stopped,
                   bool_or(c.number = $4 AND c.can_write_until > now()) AS open,
                   bool_or(c.number = $4 AND c.free_until > now()) AS free
              FROM whatsapp.chats c WHERE c.phone IS NOT NULL GROUP BY c.phone
        ), people AS MATERIALIZED (
            SELECT p.n, p.key, p.person, p.written, p.digits, p.cells, p.unticked,
                   coalesce(c.open, false) AS open,
                   coalesce(c.free OR c.open AND NOT $5, false) AS free,
                   starts_with(p.digits, $11) AS priced,
                   CASE WHEN p.digits IS NULL THEN 'no_phone'
                        WHEN row_number() OVER (PARTITION BY p.digits, p.unticked
                                                ORDER BY p.empty, p.n) > 1 THEN 'twice'
                        WHEN c.blocked THEN 'blocked'
                        WHEN $5 AND c.stopped THEN 'asked_to_stop'
                        WHEN $5 AND p.digits ~ '^1\d{{10}}$'
                         AND substr(p.digits, 2, 3)::int <> ALL ($6) THEN 'united_states'
                        WHEN p.empty THEN 'no_value'
                   END AS why
              FROM picked p LEFT JOIN chats c ON c.phone = '+' || p.digits
        )"
    )
}

async fn read_audience(conn: &mut PgConnection, ready: &Ready) -> anyhow::Result<WhatsAppAudience> {
    let sql = format!(
        "{}, gets AS (
            SELECT * FROM people WHERE why IS NULL AND NOT unticked
        )
        SELECT (SELECT count(*) FROM gets) AS people,
               (SELECT count(*) FROM gets WHERE NOT open) AS first,
               (SELECT count(*) FROM gets WHERE priced AND NOT free) AS charged,
               (SELECT count(*) FROM gets WHERE NOT priced) AS elsewhere,
               (SELECT coalesce(jsonb_agg(jsonb_build_array(why, many) ORDER BY many DESC, why), '[]')
                  FROM (SELECT why, count(*) AS many FROM people
                         WHERE why IS NOT NULL AND NOT unticked GROUP BY why) w) AS left_out",
        ready.people,
    );
    let row = ready
        .bind(sqlx::query(AssertSqlSafe(sql)))
        .fetch_one(conn)
        .await
        .map_err(map_find_error)?;
    let count = |name: &str| row.try_get::<i64, _>(name).map(i64::unsigned_abs);
    let Stored(left_out) = row.try_get("left_out")?;
    Ok(WhatsAppAudience {
        people: count("people")?,
        first: count("first")?,
        charged: count("charged")?,
        elsewhere: count("elsewhere")?,
        left_out,
    })
}

impl Database {
    /// The lists of the person who asks that have a column with phone numbers.
    pub fn whatsapp_phone_lists(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppPhoneList>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let mut lists = Vec::new();
                for list in phone_lists(&mut *conn).await? {
                    let sql = format!(
                        "SELECT count(DISTINCT digits) + count(*) FILTER (WHERE digits IS NULL) \
                           FROM (SELECT nullif(regexp_replace({}::text, '\\D', '', 'g'), '') \
                                   FROM org.{}) p (digits)",
                        quote_identifier(&list.phone),
                        quote_identifier(&list.view),
                    );
                    let people: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
                        .fetch_one(&mut *conn)
                        .await
                        .context("count the people of a list")?;
                    lists.push(WhatsAppPhoneList {
                        id: list.view,
                        name: list.name,
                        phone: list.phone,
                        people: people.unsigned_abs(),
                    });
                }
                Ok(lists)
            })
            .await
        })
    }

    /// Who would get a campaign, worked out as the person who asks. Nothing when there is no
    /// such list with phone numbers, or not for them.
    pub fn whatsapp_audience(
        &self,
        of: WhatsAppAudienceOf,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppAudience>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                match Ready::new(&mut *conn, of).await? {
                    Some(ready) => read_audience(conn, &ready).await.map(Some),
                    None => Ok(None),
                }
            })
            .await
        })
    }
}
