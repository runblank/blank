//! A campaign on its way. Everybody in it is taken once, in the order of its audience, and their
//! message is written in the same step, so that nobody gets it twice however often the server
//! stops. It can stand still with its reason, and go on.

use std::collections::HashMap;

use anyhow::Context;
use sqlx::postgres::PgConnection;

use super::campaigns::WhatsAppCampaign;
use super::kept::{add_many, get};
use super::{StoredObject, WhatsAppBy, WhatsAppMessage, write};
use crate::Database;

/// Somebody whose turn it is. It has no `Debug`, so that nobody's name or phone number is printed
/// by accident.
#[derive(Clone)]
pub struct WhatsAppTurn {
    pub place: i32,
    pub person: String,
    pub phone: String,
    /// What their message says, by the names of its variables.
    pub values: StoredObject,
    /// The message that goes to them once more.
    message: Option<String>,
    /// Whether they count for how many people can be written to first in a day.
    counts: bool,
    blocked: bool,
    stopped: bool,
}

/// The same as Postgres gives it.
type Turn = (
    i32,
    String,
    String,
    StoredObject,
    Option<String>,
    bool,
    bool,
    bool,
);

impl From<Turn> for WhatsAppTurn {
    fn from((place, person, phone, values, message, blocked, stopped, counts): Turn) -> Self {
        WhatsAppTurn {
            place,
            person,
            phone,
            values,
            message,
            counts,
            blocked,
            stopped,
        }
    }
}

/// Who may be taken now.
#[derive(Clone, Copy, Debug)]
pub struct WhatsAppRoom {
    /// How many at most.
    pub people: u32,
    /// How many of them can be written to first. Missing when there is no limit.
    pub first: Option<u32>,
    /// Whether it is an offer, which nobody gets who stopped them.
    pub offer: bool,
}

/// What happened when it was the turn of some people.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppTurns {
    /// The ids of the messages that are to be sent now, each with its chat.
    pub messages: Vec<(String, String)>,
    /// Somebody has to wait until more people can be written to.
    pub full: bool,
}

async fn next_people(
    conn: &mut PgConnection,
    campaign: &str,
    room: WhatsAppRoom,
) -> anyhow::Result<Vec<WhatsAppTurn>> {
    let turns: Vec<Turn> = sqlx::query_as(
        "SELECT p.place, p.person, p.phone, p.values, p.message, \
                coalesce(c.blocked_at IS NOT NULL, false) AS blocked, \
                EXISTS (SELECT 1 FROM whatsapp.chats o \
                         WHERE o.phone = p.phone AND o.offers_stopped_at IS NOT NULL) AS stopped, \
                NOT coalesce(c.can_write_until > now(), false) \
                AND NOT EXISTS (SELECT 1 FROM whatsapp.chats o \
                                  JOIN whatsapp.messages m ON m.chat = o.id \
                                 WHERE o.phone = p.phone AND m.template IS NOT NULL \
                                   AND NOT m.from_customer AND m.state <> 'failed' \
                                   AND m.at > now() - interval '24 hours') AS counts \
           FROM whatsapp.campaign_people p \
           LEFT JOIN whatsapp.chats c ON c.number = p.number AND c.phone = p.phone \
          WHERE p.campaign = $1 AND p.state = 'waiting' AND p.taken_at IS NULL \
          ORDER BY p.place LIMIT $2 FOR UPDATE OF p",
    )
    .bind(campaign)
    .bind(i64::from(room.people))
    .fetch_all(conn)
    .await
    .context("read whose turn it is in a campaign")?;
    let turns = turns.into_iter().map(WhatsAppTurn::from);
    Ok(turns.collect())
}

/// The ones with these phone numbers who have no message of the campaign yet. Of two rows with the
/// same number Meta only ever had the first, and the second was left out from the start.
pub(super) async fn turns_of(
    conn: &mut PgConnection,
    campaign: &str,
    phones: &[&str],
) -> anyhow::Result<Vec<WhatsAppTurn>> {
    let turns: Vec<Turn> = sqlx::query_as(
        "SELECT place, person, phone, values, message, false, false, false \
           FROM whatsapp.campaign_people \
          WHERE campaign = $1 AND phone = ANY ($2) AND message IS NULL \
            AND (state <> 'left out' OR reason IN ('blocked', 'asked_to_stop')) \
          ORDER BY state = 'left out', place FOR UPDATE",
    )
    .bind(campaign)
    .bind(phones)
    .fetch_all(conn)
    .await
    .context("find the people of a campaign by their phone numbers")?;
    Ok(turns.into_iter().map(WhatsAppTurn::from).collect())
}

async fn leave_out(
    conn: &mut PgConnection,
    campaign: &str,
    people: &[(i32, &'static str)],
) -> anyhow::Result<()> {
    let (places, reasons): (Vec<i32>, Vec<&str>) = people.iter().copied().unzip();
    sqlx::query(
        "UPDATE whatsapp.campaign_people p SET state = 'left out', reason = o.reason \
           FROM unnest($2::int[], $3::text[]) o (place, reason) \
          WHERE p.campaign = $1 AND p.place = o.place",
    )
    .bind(campaign)
    .bind(places)
    .bind(reasons)
    .execute(conn)
    .await
    .context("leave people of a campaign out")?;
    Ok(())
}

/// Waits until nobody else takes people of this campaign or makes it stand still, and keeps it
/// like that until the change is over. Its row stays free for what Meta reports meanwhile.
pub(super) async fn hold(conn: &mut PgConnection, campaign: &str) -> anyhow::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('whatsapp campaign ' || $1, 0))")
        .bind(campaign)
        .execute(conn)
        .await
        .context("wait for a campaign")?;
    Ok(())
}

/// The chats with these people on a number, by their phone numbers. Missing ones are made.
pub(super) async fn chats_with(
    conn: &mut PgConnection,
    number: &str,
    people: &[(WhatsAppTurn, WhatsAppMessage)],
) -> anyhow::Result<HashMap<String, String>> {
    let (names, phones): (Vec<&str>, Vec<&str>) = people
        .iter()
        .map(|(turn, _)| (turn.person.as_str(), turn.phone.as_str()))
        .unzip();
    let chats: Vec<(String, String)> = sqlx::query_as(
        "INSERT INTO whatsapp.chats AS c (number, person, phone) \
         SELECT $1, w.person, w.phone FROM unnest($2::text[], $3::text[]) w (person, phone) \
             ON CONFLICT (number, phone) WHERE phone IS NOT NULL DO UPDATE \
            SET person = CASE WHEN c.person = '' THEN excluded.person ELSE c.person END \
         RETURNING c.phone, c.id",
    )
    .bind(number)
    .bind(names)
    .bind(phones)
    .fetch_all(conn)
    .await
    .context("find or make the chats of a campaign")?;
    Ok(chats.into_iter().collect())
}

/// Makes a message that Meta held back wait to be sent once more, with what it says now.
async fn again(
    conn: &mut PgConnection,
    id: &str,
    now: &WhatsAppMessage,
) -> anyhow::Result<Option<(String, String)>> {
    sqlx::query_as(
        "UPDATE whatsapp.messages \
            SET state = 'sending', at = now(), content = $2, text = $3, sent_by = $4, \
                login = $5, by_agent = $6, meta_id = NULL, error = NULL, why = NULL, \
                failed_at = NULL, try_again_at = NULL, handed_at = NULL \
          WHERE id = $1 AND state = 'failed' RETURNING id, chat",
    )
    .bind(id)
    .bind(&now.content)
    .bind(&now.text)
    .bind(&now.sent_by)
    .bind(&now.login)
    .bind(now.by_agent)
    .fetch_optional(conn)
    .await
    .context("send a message of a campaign again")
}

/// Takes the next people of a campaign and writes their messages.
async fn take(
    conn: &mut PgConnection,
    campaign: &WhatsAppCampaign,
    room: WhatsAppRoom,
    write: &mut (dyn FnMut(&WhatsAppTurn) -> Result<WhatsAppMessage, &'static str> + Send),
) -> anyhow::Result<WhatsAppTurns> {
    let (mut first, mut full) = (room.first, false);
    let (mut out, mut people) = (Vec::new(), Vec::new());
    for turn in next_people(&mut *conn, &campaign.name, room).await? {
        if turn.blocked || room.offer && turn.stopped {
            let why = if turn.blocked {
                "blocked"
            } else {
                "asked_to_stop"
            };
            out.push((turn.place, why));
            continue;
        }
        if turn.counts && first == Some(0) {
            full = true;
            continue;
        }
        let message = match write(&turn) {
            Ok(message) => message,
            Err(why) => {
                out.push((turn.place, why));
                continue;
            }
        };
        first = first.map(|left| left - u32::from(turn.counts));
        people.push((turn, message));
    }
    leave_out(&mut *conn, &campaign.name, &out).await?;
    let chats = chats_with(&mut *conn, &campaign.number, &people).await?;
    let (mut new, mut taken) = (Vec::new(), Vec::new());
    for (turn, mut message) in people {
        let Some(chat) = chats.get(&turn.phone) else {
            continue;
        };
        let known = match &turn.message {
            Some(id) => again(&mut *conn, id, &message).await?,
            None => None,
        };
        match known {
            Some((id, chat)) => taken.push((turn.place, chat, id)),
            None => {
                message.chat.clone_from(chat);
                new.push((turn.place, message));
            }
        }
    }
    let (places, messages): (Vec<i32>, Vec<WhatsAppMessage>) = new.into_iter().unzip();
    let added = add_many(&mut *conn, &messages, false).await?;
    let added = places.into_iter().zip(added);
    taken.extend(added.map(|(place, message)| (place, message.chat, message.id)));
    note_taken(conn, &campaign.name, &taken).await?;
    Ok(WhatsAppTurns {
        messages: taken.into_iter().map(|(_, chat, id)| (id, chat)).collect(),
        full,
    })
}

pub(super) async fn note_taken(
    conn: &mut PgConnection,
    campaign: &str,
    taken: &[(i32, String, String)],
) -> anyhow::Result<()> {
    let places: Vec<i32> = taken.iter().map(|(place, ..)| *place).collect();
    let chats: Vec<&str> = taken.iter().map(|(_, chat, _)| chat.as_str()).collect();
    let messages: Vec<&str> = taken.iter().map(|(.., id)| id.as_str()).collect();
    sqlx::query(
        "UPDATE whatsapp.campaign_people p \
            SET taken_at = now(), chat = t.chat, message = t.message \
           FROM unnest($2::int[], $3::text[], $4::text[]) t (place, chat, message) \
          WHERE p.campaign = $1 AND p.place = t.place",
    )
    .bind(campaign)
    .bind(places)
    .bind(chats)
    .bind(messages)
    .execute(conn)
    .await
    .context("note who of a campaign was taken")?;
    Ok(())
}

impl Database {
    /// Takes the next people of a campaign that goes out. `write` writes the message of one of
    /// them, or says in one word why it can't be filled in for them.
    pub fn take_whatsapp_turns(
        &self,
        campaign: &str,
        room: WhatsAppRoom,
        mut write_one: impl FnMut(&WhatsAppTurn) -> Result<WhatsAppMessage, &'static str>
        + Send
        + 'static,
    ) -> impl Future<Output = anyhow::Result<WhatsAppTurns>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                hold(&mut *conn, &campaign).await?;
                let row = get::<WhatsAppCampaign>(&mut *conn, &[campaign], false).await?;
                match row.filter(|row| matches!(row.state.as_str(), "sending" | "held")) {
                    Some(row) => take(conn, &row, room, &mut write_one).await,
                    None => Ok(WhatsAppTurns::default()),
                }
            })
            .await
        })
    }
}
