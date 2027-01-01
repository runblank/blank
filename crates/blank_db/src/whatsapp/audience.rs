//! Who a campaign is for: people of one of the owner's own lists. Postgres works it out, as
//! the person who asks, and only the part that is shown is read.

use anyhow::Context;
use blank_core::{Filter, Json};
use serde::Deserialize;
use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, PgConnection, Row};

use super::people::{PhoneList, phone_list, phone_lists};
use super::{Stored, WhatsAppBy, read};
use crate::finds::{filters_to_json, map_find_error, search_words};
use crate::{Database, quote_identifier};

/// The most people one read gives.
const MOST_PEOPLE: u64 = 200;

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

/// What the columns of such a list are called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppListColumns {
    pub id: String,
    pub name: String,
    /// The name that is shown, and the one in the table when the column can be edited.
    pub columns: Vec<(String, Option<String>)>,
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
    /// The columns whose values are also needed as they are, whatever the list shows of them,
    /// such as the ones with an amount.
    pub exact: Vec<String>,
    /// The campaigns whose people don't get this one.
    pub after: Vec<String>,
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

/// Which of them to read with the values of their row.
#[derive(Clone, Default)]
pub struct WhatsAppAudiencePage {
    pub search: Option<String>,
    /// Also the ones who don't get it.
    pub everybody: bool,
    /// Also the keys of all rows that are found, for ticking them at once.
    pub keys: bool,
    pub from: u64,
    pub count: u64,
}

/// Who gets a campaign, and who doesn't.
#[derive(Clone, Default)]
pub struct WhatsAppAudience {
    /// How many get it.
    pub people: u64,
    /// How many of them count for what can be written to first in a day.
    pub first: u64,
    /// The ones Meta charges for: the first digits of their phone numbers, and how many.
    pub charged: Vec<(String, u64)>,
    /// Why others don't get it, in one word, and how many.
    pub left_out: Vec<(String, u64)>,
    /// The names and phone numbers picked by hand that nobody in the list has.
    pub nobody: Vec<String>,
    /// The phone numbers of whoever was left out by a name or a number.
    pub gone: Vec<String>,
    /// How many rows the search leaves, and how many the whole list has.
    pub found: u64,
    pub all: u64,
    pub rows: Vec<WhatsAppAudiencePerson>,
    pub keys: Vec<Json>,
}

/// One row of the list. It has no `Debug`, so that nobody's name or phone number is printed by
/// accident.
#[derive(Clone)]
pub struct WhatsAppAudiencePerson {
    pub key: Json,
    pub person: String,
    pub phone: String,
    /// What each column holds, as a message writes it.
    pub values: Vec<(String, String)>,
    /// What the columns in `exact` hold, as it is.
    pub exact: Vec<(String, String)>,
    /// Why they don't get it, in one word.
    pub left_out: Option<String>,
    /// Somebody unticked them.
    pub unticked: bool,
}

/// An audience with the SQL that works it out.
pub(super) struct Ready {
    of: WhatsAppAudienceOf,
    words: Vec<String>,
    /// The names of the list's columns, in the order of `cells`.
    columns: Vec<String>,
    /// Those whose values stand behind them in `cells` as they are.
    exact: Vec<String>,
    /// Everybody the filters leave as the table `people`. It takes the first 13 values.
    pub(super) people: String,
    view: String,
}

impl Ready {
    /// Nothing when there is no such list, or none with phone numbers.
    pub(super) async fn new(
        conn: &mut PgConnection,
        of: WhatsAppAudienceOf,
        search: Option<&str>,
    ) -> anyhow::Result<Option<Ready>> {
        let Some(list) = phone_list(&mut *conn, of.list.clone(), String::new()).await? else {
            return Ok(None);
        };
        // A day in a message is read weeks later, so it has its year. A number that its format has
        // no room for is written in full in the place of the `#` that Postgres writes for it.
        let columns: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT s.name, CASE
                    WHEN s.type_id = 'date'::regtype
                        THEN format('to_char(t.%I, ''FMMonth FMDD, YYYY'')', s.name)
                    WHEN s.type_id IN ('timestamp'::regtype, 'timestamptz'::regtype)
                        THEN format('to_char(t.%I, ''FMMonth FMDD, YYYY "at" FMHH12:MI am'')',
                                    s.name)
                    WHEN s.category = 'N'
                        THEN format(
                            $$CASE WHEN regexp_count(%1$s, '#') > %2$s
                                   THEN regexp_replace(%1$s, '#[#,. ]*#|#', rtrim(to_char(
                                            t.%3$I, 'FM999,999,999,999,999,990.999999'), '.'))
                                   ELSE %1$s END$$,
                            blank.list_cell_expr($1, s.name),
                            regexp_count(coalesce(s.settings->'formats'->>(s.name), ''), '#'),
                            s.name)
                    ELSE blank.list_cell_expr($1, s.name) END,
                    CASE WHEN s.category = 'N'
                        THEN format('trim_scale(t.%I::numeric)::text', s.name)
                        ELSE format('t.%I::text', s.name) END
                 FROM blank.list_shape($1) s WHERE s.shown ORDER BY s.place"#,
        )
        .bind(&of.list)
        .fetch_all(&mut *conn)
        .await
        .context("read the columns of an audience")?;
        let words = search_words(search);
        let (key, filtered, searched): (String, String, String) = sqlx::query_as(
            "SELECT r.row_key, blank.list_filter_where($1, $2::jsonb), \
                    blank.list_search_where($1, $3) FROM blank.list_row_sql($1) r",
        )
        .bind(&of.list)
        .bind(filters_to_json(&of.filters).to_string())
        .bind(&words)
        .fetch_one(&mut *conn)
        .await
        .map_err(map_find_error)?;
        let as_they_are = columns.iter().filter(|(name, ..)| of.exact.contains(name));
        let (exact, mut behind): (Vec<String>, Vec<String>) = as_they_are
            .map(|(name, _, whole)| (name.clone(), whole.clone()))
            .unzip();
        let (columns, mut cells): (Vec<String>, Vec<String>) = columns
            .into_iter()
            .map(|(name, shown, _)| (name, shown))
            .unzip();
        cells.append(&mut behind);
        let people = people_sql(&list, &key, &cells.join(", "), &filtered, &searched);
        Ok(Some(Ready {
            of,
            words,
            columns,
            exact,
            people,
            view: list.view,
        }))
    }

    /// What a row holds in a column: as the list shows it, or as it is.
    pub(super) fn cell(
        &self,
        cells: &[Option<String>],
        column: &str,
        exact: bool,
    ) -> Option<String> {
        let (before, names) = match exact {
            true => (self.columns.len(), &self.exact),
            false => (0, &self.columns),
        };
        let place = names.iter().position(|known| known == column)?;
        cells.get(before + place)?.clone()
    }

    /// Binds what the table `people` takes.
    pub(super) fn bind<'q>(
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
            .bind(&self.words)
            .bind(&of.number)
            .bind(of.offer.is_some())
            .bind(of.offer.clone().unwrap_or_default())
            .bind(home.code)
            .bind(home.least)
            .bind(home.most)
            .bind(needs.collect::<Vec<i32>>())
            .bind(Stored(&of.only))
            .bind(Stored(&of.leave_out))
            .bind(&of.after)
    }
}

/// The digits of a phone number with those of its country, as `digits`, and nothing when it can't
/// be one. Without a country it is one of the country of the number that a campaign goes out from.
fn digits_of(written: &str) -> String {
    format!(
        r"LATERAL (
            SELECT CASE WHEN length(whole) BETWEEN 7 AND 15 THEN whole END AS digits
              FROM (SELECT CASE
                       WHEN {written} !~ '^[\s\d+().-]+$' THEN NULL
                       WHEN {written} ~ '^\s*(\+|00)' THEN bare
                       WHEN length(bare) BETWEEN $8 AND $9 THEN $7 || bare
                       WHEN starts_with(bare, $7)
                        AND length(bare) - length($7) BETWEEN $8 AND $9 THEN bare
                   END AS whole
                      FROM (SELECT ltrim(regexp_replace({written}, '\D', '', 'g'), '0')) b (bare)
                   ) w)"
    )
}

/// The names and numbers among these picked by hand, each with its digits.
fn texts_of(picked: &str) -> String {
    let digits = digits_of("one #>> '{}'");
    format!(
        "jsonb_array_elements({picked}::jsonb) e (one) CROSS JOIN {digits} d \
          WHERE jsonb_typeof(one) <> 'object'"
    )
}

/// Whether a row is one of these picked by hand, by its name or its phone number.
fn is_named(picked: &str) -> String {
    let texts = texts_of(picked);
    format!(
        "(coalesce(lower(btrim(person)) IN (SELECT lower(btrim(one #>> '{{}}')) FROM {texts}), \
            false) OR coalesce(digits IN (SELECT d.digits FROM {texts}), false))"
    )
}

/// The same, also by its key.
fn is_among(picked: &str) -> String {
    format!(
        "(coalesce(key IN (SELECT one FROM jsonb_array_elements({picked}::jsonb) e (one) \
            WHERE jsonb_typeof(one) = 'object'), false) OR {})",
        is_named(picked)
    )
}

/// The names and numbers picked by hand that nobody in the list has.
fn nobody() -> String {
    let of = |picked: &str| {
        let texts = texts_of(picked);
        format!(
            "SELECT one #>> '{{}}' AS asked FROM {texts} \
                AND lower(btrim(one #>> '{{}}')) NOT IN \
                    (SELECT lower(btrim(person)) FROM everyone WHERE person IS NOT NULL) \
                AND (d.digits IS NULL OR d.digits NOT IN \
                    (SELECT digits FROM everyone WHERE digits IS NOT NULL))"
        )
    };
    format!("{} UNION {}", of("$11"), of("$12"))
}

/// Everybody the filters leave, in the order of the list, with why they don't get it. Nobody
/// gets it twice: of the rows with the same phone number, the first one that can be filled in
/// counts. Whoever is left out is left out with every row that has their phone number, whichever
/// of them was meant.
fn people_sql(list: &PhoneList, key: &str, cells: &str, filtered: &str, searched: &str) -> String {
    let (view, person, phone) = (
        quote_identifier(&list.view),
        quote_identifier(&list.person),
        quote_identifier(&list.phone),
    );
    let (only, left_out) = (is_among("$11"), is_among("$12"));
    let (in_row, in_list) = (
        digits_of("r.written"),
        digits_of(&format!("t.{phone}::text")),
    );
    format!(
        r"WITH rows AS (
            SELECT row_number() OVER () AS n, {key} AS key, t.{person}::text AS person,
                   t.{phone}::text AS written, ARRAY[{cells}]::text[] AS cells,
                   true{searched} AS looked
              FROM org.{view} t{filtered}
        ), whole AS (
            SELECT r.*, d.digits,
                   EXISTS (SELECT 1 FROM unnest($10::int[]) needed (place)
                            WHERE coalesce(btrim(r.cells[needed.place]), '') = '') AS empty
              FROM rows r CROSS JOIN {in_row} d
        ), everyone AS (
            SELECT {key} AS key, t.{person}::text AS person, d.digits
              FROM org.{view} t CROSS JOIN {in_list} d
             WHERE jsonb_array_length($11::jsonb) + jsonb_array_length($12::jsonb) > 0
        ), gone AS (
            SELECT digits FROM everyone WHERE digits IS NOT NULL AND {left_out}
        ), picked AS (
            SELECT w.*, jsonb_array_length($11::jsonb) > 0 AND NOT {only} OR {left_out}
                   OR coalesce(w.digits IN (SELECT digits FROM gone), false)
                   OR EXISTS (SELECT 1 FROM whatsapp.campaign_people e
                               WHERE e.campaign = ANY ($13) AND e.phone = '+' || w.digits
                                 AND e.sent_at IS NOT NULL) AS unticked
              FROM whole w
        ), chats AS (
            SELECT c.phone, bool_or(c.number = $4 AND c.blocked_at IS NOT NULL) AS blocked,
                   bool_or(c.offers_stopped_at IS NOT NULL) AS stopped,
                   bool_or(c.number = $4 AND c.can_write_until > now()) AS open,
                   bool_or(c.number = $4 AND c.free_until > now()) AS free
              FROM whatsapp.chats c WHERE c.phone IS NOT NULL GROUP BY c.phone
        ), people AS MATERIALIZED (
            SELECT p.n, p.key, p.person, p.written, p.digits, p.cells, p.looked, p.unticked,
                   coalesce(c.open, false) AS open,
                   coalesce(c.free, false) AS free,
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

/// One row as Postgres gives it.
#[derive(Deserialize)]
struct Found {
    key: Option<Json>,
    person: Option<String>,
    written: Option<String>,
    cells: Vec<Option<String>>,
    why: Option<String>,
    unticked: bool,
}

async fn read_audience(
    conn: &mut PgConnection,
    ready: &Ready,
    page: &WhatsAppAudiencePage,
) -> anyhow::Result<WhatsAppAudience> {
    let sql = format!(
        "{}, shown AS (
            SELECT * FROM people WHERE looked AND ($14 OR why IS NULL AND NOT unticked)
        ), part AS (
            SELECT * FROM shown ORDER BY n LIMIT $16 OFFSET $17
        ), gets AS (
            SELECT * FROM people WHERE why IS NULL AND NOT unticked
        )
        SELECT (SELECT count(*) FROM gets) AS people,
               (SELECT count(*) FROM gets WHERE NOT open) AS first,
               (SELECT coalesce(jsonb_agg(jsonb_build_array(code, many)), '[]')
                  FROM (SELECT left(digits, 4) AS code, count(*) AS many FROM gets
                         WHERE NOT free GROUP BY 1) c) AS charged,
               (SELECT count(*) FROM shown) AS found,
               (SELECT count(*) FROM org.{}) AS whole,
               (SELECT coalesce(jsonb_agg(jsonb_build_array(why, many) ORDER BY many DESC, why), '[]')
                  FROM (SELECT why, count(*) AS many FROM people
                         WHERE why IS NOT NULL AND NOT unticked GROUP BY why) w) AS left_out,
               (SELECT coalesce(jsonb_agg(to_jsonb(part) ORDER BY n), '[]') FROM part) AS rows,
               (SELECT coalesce(jsonb_agg(asked ORDER BY asked), '[]') FROM ({}) n) AS nobody,
               (SELECT coalesce(jsonb_agg(DISTINCT '+' || digits), '[]') FROM everyone
                 WHERE digits IS NOT NULL AND {}) AS gone,
               CASE WHEN $15 THEN (SELECT coalesce(jsonb_agg(key ORDER BY n), '[]') FROM shown
                                    WHERE key IS NOT NULL) ELSE '[]' END AS keys",
        ready.people,
        quote_identifier(&ready.view),
        nobody(),
        is_named("$12"),
    );
    let row = ready
        .bind(sqlx::query(AssertSqlSafe(sql)))
        .bind(page.everybody)
        .bind(page.keys)
        .bind(page.count.min(MOST_PEOPLE) as i64)
        .bind(i64::try_from(page.from).unwrap_or(i64::MAX))
        .fetch_one(conn)
        .await
        .map_err(map_find_error)?;
    let count = |name: &str| row.try_get::<i64, _>(name).map(i64::unsigned_abs);
    let Stored(charged) = row.try_get("charged")?;
    let Stored(left_out) = row.try_get("left_out")?;
    let Stored(nobody) = row.try_get("nobody")?;
    let Stored(gone) = row.try_get("gone")?;
    let Stored(keys) = row.try_get("keys")?;
    let Stored(rows): Stored<Vec<Found>> = row.try_get("rows")?;
    let rows = rows.into_iter().map(|found| {
        let mut cells = found.cells.into_iter().map(Option::unwrap_or_default);
        let mut of = |names: &[String]| names.iter().cloned().zip(cells.by_ref()).collect();
        let written = found.written.unwrap_or_default();
        WhatsAppAudiencePerson {
            key: found.key.unwrap_or_default(),
            person: found.person.unwrap_or_else(|| written.clone()),
            phone: written,
            values: of(&ready.columns),
            exact: of(&ready.exact),
            left_out: found.why,
            unticked: found.unticked,
        }
    });
    Ok(WhatsAppAudience {
        people: count("people")?,
        first: count("first")?,
        charged,
        left_out,
        nobody,
        gone,
        found: count("found")?,
        all: count("whole")?,
        rows: rows.collect(),
        keys,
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

    /// The same lists with their columns, and without counting anybody.
    pub fn whatsapp_list_columns(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppListColumns>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let lists = phone_lists(conn).await?.into_iter();
                let lists = lists.map(|list| WhatsAppListColumns {
                    id: list.view,
                    name: list.name,
                    columns: list.columns,
                });
                Ok(lists.collect())
            })
            .await
        })
    }

    /// Who would get a campaign, worked out as the person who asks. Nothing when there is no
    /// such list with phone numbers, or not for them.
    pub fn whatsapp_audience(
        &self,
        of: WhatsAppAudienceOf,
        page: WhatsAppAudiencePage,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppAudience>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                match Ready::new(&mut *conn, of, page.search.as_deref()).await? {
                    Some(ready) => read_audience(conn, &ready, &page).await.map(Some),
                    None => Ok(None),
                }
            })
            .await
        })
    }
}
