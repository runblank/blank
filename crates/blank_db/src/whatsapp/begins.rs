//! A campaign begins: who gets it is read from the list once, and stays like that.

use std::collections::BTreeMap;

use anyhow::Context;
use sqlx::postgres::{PgConnection, PgRow};
use sqlx::{AssertSqlSafe, Row};

use super::audience::Ready;
use super::{Stored, WhatsAppAudienceOf, WhatsAppBy, read, write};
use crate::{Database, finds::map_find_error};

/// How many people are read and written at once.
const AT_ONCE: usize = 500;

/// A campaign that begins now.
#[derive(Clone, Default)]
pub struct WhatsAppBegins {
    pub campaign: String,
    pub audience: WhatsAppAudienceOf,
    /// What the message of everybody says the same, by the names of its variables.
    pub texts: BTreeMap<String, String>,
    /// The column that each of the other variables takes its value from, as the list shows it.
    pub columns: BTreeMap<String, String>,
    /// The same for the ones that take it as it is, such as an amount.
    pub exact: BTreeMap<String, String>,
    /// How many get it on each day, when it takes several.
    pub days: Vec<u64>,
    /// What it costs about, in ten-thousandths of the currency.
    pub cost: i64,
}

impl WhatsAppBegins {
    /// What this row's message says, by the names of its variables.
    fn values(&self, ready: &Ready, cells: &[Option<String>]) -> Stored<BTreeMap<String, String>> {
        let mut values = self.texts.clone();
        for (from, exact) in [(&self.columns, false), (&self.exact, true)] {
            for (variable, column) in from {
                let cell = ready.cell(cells, column, exact);
                values.insert(variable.clone(), cell.unwrap_or_default());
            }
        }
        Stored(values)
    }

    /// How many days after today the one with this place gets it.
    fn day(&self, place: u64) -> Option<i32> {
        let mut until = 0;
        let day = self.days.iter().position(|people| {
            until += people;
            place < until
        })?;
        day.try_into().ok()
    }
}

/// Writes these people of the campaign behind the place `last`, and gives how many get it after
/// `before` others.
async fn keep(
    conn: &mut PgConnection,
    begins: &WhatsAppBegins,
    ready: &Ready,
    rows: &[PgRow],
    (before, last): (u64, i32),
) -> anyhow::Result<u64> {
    let mut sql = sqlx::QueryBuilder::new(
        "INSERT INTO whatsapp.campaign_people \
         (campaign, place, number, person, phone, row, values, state, reason, goes_out_on) ",
    );
    let mut get_it = before;
    let mut all = Vec::with_capacity(rows.len());
    for row in rows {
        let why: Option<String> = row.try_get("why")?;
        let cells: Vec<Option<String>> = row.try_get("cells")?;
        let day = match why {
            Some(_) => None,
            None => {
                get_it += 1;
                begins.day(get_it - 1)
            }
        };
        all.push((row, begins.values(ready, &cells), why, day));
    }
    sql.push_values(all, |mut one, (row, values, why, day)| {
        let state = if why.is_some() { "left out" } else { "waiting" };
        one.push_bind(&begins.campaign)
            .push_bind(last + row.get::<i32, _>("place"))
            .push_bind(&begins.audience.number)
            .push_bind(row.get::<String, _>("person"))
            .push_bind(row.get::<Option<String>, _>("phone"))
            .push_bind(row.get::<Option<Stored<serde_json::Value>>, _>("key"))
            .push_bind(values)
            .push_bind(state)
            .push_bind(why)
            .push("current_date + ")
            .push_bind_unseparated(day)
            .push_unseparated("::int");
    });
    let kept = sql.build().execute(conn).await;
    kept.context("keep the people of a campaign")?;
    Ok(get_it)
}

impl Database {
    /// Begins a campaign that is scheduled: reads its list as the person, and keeps everybody in it
    /// with what their message says. All of them or nobody. Gives how many get it, and nothing when
    /// it has begun before or there is no such list for the person.
    pub fn begin_whatsapp_campaign(
        &self,
        begins: WhatsAppBegins,
    ) -> impl Future<Output = anyhow::Result<Option<u64>>> + Send + 'static {
        self.read_who_is_in(begins, false)
    }

    /// Reads anew who is in a campaign that goes out already. Whoever got it stays, and doesn't get
    /// it twice.
    pub fn read_whatsapp_campaign_again(
        &self,
        mut begins: WhatsAppBegins,
    ) -> impl Future<Output = anyhow::Result<Option<u64>>> + Send + 'static {
        begins.audience.after.push(begins.campaign.clone());
        self.read_who_is_in(begins, true)
    }

    fn read_who_is_in(
        &self,
        begins: WhatsAppBegins,
        again: bool,
    ) -> impl Future<Output = anyhow::Result<Option<u64>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |list| {
                let of = begins.audience.clone();
                let Some(ready) = Ready::new(&mut *list, of, None).await? else {
                    return Ok(None);
                };
                let sql = format!(
                    "DECLARE everybody NO SCROLL CURSOR FOR {} \
                     SELECT (row_number() OVER (ORDER BY n))::int AS place, \
                            coalesce(person, '') AS person, key, cells, why, \
                            coalesce('+' || digits, written) AS phone \
                       FROM people WHERE NOT unticked ORDER BY n",
                    ready.people
                );
                let declared = ready.bind(sqlx::query(AssertSqlSafe(sql)));
                declared.execute(&mut *list).await.map_err(map_find_error)?;
                write(&db, WhatsAppBy::Blank, async |conn| {
                    let last = match again {
                        true => Some(forget(&mut *conn, &begins.campaign).await?),
                        false => begin(&mut *conn, &begins).await?.then_some(0),
                    };
                    let Some(last) = last else {
                        return Ok(None);
                    };
                    let mut get_it = 0;
                    loop {
                        let next = format!("FETCH {AT_ONCE} FROM everybody");
                        let rows = sqlx::query(AssertSqlSafe(next)).fetch_all(&mut *list).await;
                        let rows = rows.context("read the people of a campaign")?;
                        if rows.is_empty() {
                            return Ok(Some(get_it));
                        }
                        get_it = keep(&mut *conn, &begins, &ready, &rows, (get_it, last)).await?;
                    }
                })
                .await
            })
            .await
        })
    }
}

/// Forgets who was in a campaign and didn't get it, and gives the last place that is taken.
async fn forget(conn: &mut PgConnection, campaign: &str) -> anyhow::Result<i32> {
    sqlx::query("DELETE FROM whatsapp.campaign_people WHERE campaign = $1 AND message IS NULL")
        .bind(campaign)
        .execute(&mut *conn)
        .await
        .context("forget who was in a campaign before")?;
    let last = "SELECT coalesce(max(place), 0) FROM whatsapp.campaign_people WHERE campaign = $1";
    let last = sqlx::query_scalar(last)
        .bind(campaign)
        .fetch_one(conn)
        .await;
    last.context("read the last place in a campaign")
}

/// Marks it as going out. Gives whether nobody else did, so that it begins only once.
async fn begin(conn: &mut PgConnection, begins: &WhatsAppBegins) -> anyhow::Result<bool> {
    let waits = sqlx::query(
        "SELECT 1 FROM whatsapp.campaigns WHERE name = $1 AND state = 'scheduled' FOR UPDATE",
    )
    .bind(&begins.campaign)
    .fetch_optional(&mut *conn)
    .await
    .context("look whether a campaign waits for its time")?;
    if waits.is_none() {
        return Ok(false);
    }
    sqlx::query("DELETE FROM whatsapp.campaign_people WHERE campaign = $1")
        .bind(&begins.campaign)
        .execute(&mut *conn)
        .await
        .context("forget who was in a campaign before")?;
    sqlx::query(
        "UPDATE whatsapp.campaigns \
            SET state = 'sending', state_at = now(), started_at = now(), ended_at = NULL, \
                why = NULL, people = 0, left_out = 0, cost = $2 / 10000.0 \
          WHERE name = $1",
    )
    .bind(&begins.campaign)
    .bind(begins.cost)
    .execute(conn)
    .await
    .context("begin a campaign")?;
    Ok(true)
}
