//! Adding up what was sent, what it cost, and calls: as Meta counted it, and from the last day
//! it counted on from the messages and calls that are here.

use anyhow::Context;
use sqlx::{AssertSqlSafe, PgConnection};

use super::days::COUNTED;
use super::{WhatsAppBy, read};
use crate::Database;

/// Which days to add up, both included, as `2027-01-31`.
#[derive(Clone, Debug, Default)]
pub struct WhatsAppFiguresOf {
    pub from: String,
    pub to: String,
    /// Only one number.
    pub number: Option<String>,
    /// Into what the days are put together: `day`, `week` or `month`.
    pub by: &'static str,
    /// Each country by itself. Only what is counted here has it in any case.
    pub countries: bool,
    /// Only people of one country. What is counted here comes from all of them.
    pub country: Option<String>,
    /// Only costs in this currency are added up.
    pub currency: String,
}

/// What was counted of one thing in one stretch of time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppFigure {
    /// The first day of the stretch.
    pub day: String,
    pub number: String,
    /// The country's code. For what is counted here it is how the phone number or Meta's id
    /// of the person begins.
    pub country: String,
    /// For messages `template`, `reply` or `received`. For costs the kind, such as `marketing`
    /// or `reply`, with `free` or `charged`. For calls `in` or `out`.
    pub what: String,
    /// How many.
    pub count: i64,
    /// Of messages how many arrived, of free ones how many were free after an ad, and of calls
    /// the seconds.
    pub more: i64,
    /// What Meta charged, in ten-thousandths of the currency. For calls that are counted here
    /// it is how often six seconds had begun.
    pub cost: i64,
}

/// What was counted by Meta and what here, never the same day of a number in both.
#[derive(Clone, Debug, Default)]
pub struct WhatsAppFigures {
    pub at_meta: Vec<WhatsAppFigure>,
    pub here: Vec<WhatsAppFigure>,
}

/// The first day there is anything of, all countries that Meta named, and whether it says what
/// it charges.
#[derive(Clone, Debug, Default)]
pub struct WhatsAppFiguresKept {
    pub first_day: Option<String>,
    pub countries: Vec<String>,
    /// Meta didn't say what it charged the last time it charged something.
    pub untold: bool,
}

/// One of them as Postgres gives it.
type Row = (String, String, String, String, i64, i64, i64);

impl From<Row> for WhatsAppFigure {
    fn from((day, number, country, what, count, more, cost): Row) -> Self {
        WhatsAppFigure {
            day,
            number,
            country,
            what,
            count,
            more,
            cost,
        }
    }
}

/// What both queries give, out of rows with these names.
const SUMS: &str = "date_trunc($4, day)::date::text AS day, number, country, what, \
    sum(count)::bigint AS count, sum(more)::bigint AS more, \
    (sum(cost) * 10000)::bigint AS cost";

fn at_meta() -> String {
    format!(
        "WITH kept AS (
            SELECT day, number, country, kind AS what, sent AS count, delivered AS more,
                   0::numeric AS cost, NULL::text AS currency
              FROM whatsapp.message_days
             UNION ALL
            SELECT day, number, country, category || CASE WHEN free THEN ' free' ELSE ' charged' END,
                   messages, after_ad, cost, currency
              FROM whatsapp.costs WHERE category <> 'call'
             UNION ALL
            SELECT day, number, country, 'out', 0, 0, cost, currency
              FROM whatsapp.costs WHERE category = 'call'
             UNION ALL
            SELECT day, number, country, CASE WHEN from_customer THEN 'in' ELSE 'out' END, calls,
                   seconds, 0, NULL
              FROM whatsapp.call_days
        ), found AS (
            SELECT day, number, CASE WHEN $5 THEN country ELSE '' END AS country, what, count, more,
                   CASE WHEN currency = $7 THEN cost ELSE 0 END AS cost
              FROM kept
             WHERE day BETWEEN $1::date AND $2::date AND ($3::text IS NULL OR number = $3)
               AND ($6::text IS NULL OR country = $6)
        )
        SELECT {SUMS} FROM found GROUP BY 1, number, country, what"
    )
}

/// Messages of a phone that Blank shares the number with don't go through Meta's service, and
/// neither do the lines that only say what happened in a chat.
fn here() -> String {
    format!(
        "WITH counted AS ({COUNTED} WHERE $3::text IS NULL OR n.name = $3),
        since AS (
            SELECT number,
                   greatest($1::date, connected_at, messages + 1)::timestamptz AS messages,
                   greatest($1::date, connected_at, costs + 1)::timestamptz AS costs,
                   greatest($1::date, connected_at, calls + 1)::timestamptz AS calls
              FROM counted
        ), written AS (
            SELECT m.*, s.messages, s.costs, c.from_ad_at <= m.at AND c.free_until > m.at AS ad,
                   CASE WHEN NOT c.is_group THEN coalesce(left(c.phone, 5), left(c.meta_id, 3))
                   END AS who
              FROM since s
              JOIN whatsapp.messages m ON m.number = s.number AND m.at < $2::date + 1
               AND m.at >= least(s.messages, s.costs)
              JOIN whatsapp.chats c ON c.id = m.chat
             WHERE NOT m.on_phone AND m.kind <> 'system'
               AND (m.from_customer OR m.state IN ('accepted', 'delivered', 'read'))
        ), found AS (
            SELECT at AS day, number, who,
                   CASE WHEN from_customer THEN 'received' WHEN template IS NULL THEN 'reply'
                        ELSE 'template' END AS what,
                   1 AS count, (from_customer OR state <> 'accepted')::int AS more,
                   0::numeric AS cost
              FROM written WHERE at >= messages
             UNION ALL
            SELECT at, number, who,
                   CASE WHEN counted_as LIKE '%marketing%' THEN 'marketing'
                        WHEN counted_as LIKE '%utility%' THEN 'utility'
                        WHEN counted_as LIKE 'authentication%' THEN 'authentication'
                        ELSE 'reply' END || CASE WHEN cost = 0 THEN ' free' ELSE ' charged' END,
                   1, coalesce(ad, false)::int, 0
              FROM written
             WHERE at >= costs AND counted_as IS NOT NULL AND state IN ('delivered', 'read')
             UNION ALL
            SELECT k.started_at, k.number, coalesce(left(c.phone, 5), left(c.meta_id, 3)),
                   CASE WHEN k.from_customer THEN 'in' ELSE 'out' END, 1, k.seconds,
                   ceil(k.seconds / 6.0) / 10000
              FROM since s
              JOIN whatsapp.calls k ON k.number = s.number AND k.started_at >= s.calls
               AND k.started_at < $2::date + 1 AND k.answered
              JOIN whatsapp.chats c ON c.id = k.chat
        ), named AS (
            SELECT day, number, coalesce(who, '') AS country, what, count, more, cost FROM found
        )
        SELECT {SUMS} FROM named GROUP BY 1, number, country, what"
    )
}

/// The days of Meta and what is kept beside them.
async fn add_up(
    conn: &mut PgConnection,
    of: &WhatsAppFiguresOf,
) -> anyhow::Result<WhatsAppFigures> {
    let (at_meta, here) = (at_meta(), here());
    let at_meta: Vec<Row> = sqlx::query_as(AssertSqlSafe(at_meta))
        .bind(&of.from)
        .bind(&of.to)
        .bind(&of.number)
        .bind(of.by)
        .bind(of.countries)
        .bind(&of.country)
        .bind(&of.currency)
        .fetch_all(&mut *conn)
        .await
        .context("add up what Meta counted")?;
    let here: Vec<Row> = sqlx::query_as(AssertSqlSafe(here))
        .bind(&of.from)
        .bind(&of.to)
        .bind(&of.number)
        .bind(of.by)
        .fetch_all(conn)
        .await
        .context("add up what Meta hasn't counted yet")?;
    let figures = |rows: Vec<Row>| rows.into_iter().map(Into::into).collect();
    Ok(WhatsAppFigures {
        at_meta: figures(at_meta),
        here: figures(here),
    })
}

impl Database {
    /// What was sent, what it cost, and calls, as far as the person sees the numbers.
    pub fn whatsapp_figures(
        &self,
        of: WhatsAppFiguresOf,
    ) -> impl Future<Output = anyhow::Result<WhatsAppFigures>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                add_up(conn, &of).await
            })
            .await
        })
    }

    /// From when there are figures, and for which countries.
    pub fn whatsapp_figures_kept(
        &self,
    ) -> impl Future<Output = anyhow::Result<WhatsAppFiguresKept>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let kept = sqlx::query_as(
                    "SELECT least((SELECT min(day) FROM whatsapp.message_days),
                                  (SELECT min(day) FROM whatsapp.costs),
                                  (SELECT min(day) FROM whatsapp.call_days),
                                  (SELECT min(connected_at)::date FROM whatsapp.numbers))::text
                                AS first_day,
                            ARRAY(SELECT country FROM whatsapp.message_days
                                   WHERE country <> '' GROUP BY country
                                   UNION SELECT country FROM whatsapp.costs
                                   WHERE country <> '' GROUP BY country
                                   UNION SELECT country FROM whatsapp.call_days
                                   WHERE country <> '' GROUP BY country
                                   ORDER BY country) AS countries,
                            coalesce((SELECT currency IS NULL FROM whatsapp.costs
                                       WHERE NOT free ORDER BY day DESC LIMIT 1), false) AS untold",
                );
                let kept = kept.fetch_one(conn).await;
                let (first_day, countries, untold) =
                    kept.context("read from when there are figures")?;
                Ok(WhatsAppFiguresKept {
                    first_day,
                    countries,
                    untold,
                })
            })
            .await
        })
    }
}
