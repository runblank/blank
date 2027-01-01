//! How far a message of the business got.

use anyhow::Context;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::people::{self, Named};
use super::{WhatsAppReport, WhatsAppTaken, news};
use crate::whatsapp::WhatsAppMessage;
use crate::whatsapp::came::move_on;
use crate::whatsapp::kept::{by_meta_id, get, save};

/// How far a message got, with what Meta says besides.
#[derive(Clone, Default)]
pub struct WhatsAppStatus {
    /// Meta's id of the message.
    pub meta_id: String,
    /// Blank's own id of it, as it was given along when the message was sent. Finds the
    /// message when Meta is quicker with its news than with its answer.
    pub id: Option<String>,
    /// As a message has it, or `played`.
    pub state: String,
    /// In ten-thousandths of the currency, when Meta says so. In a group, for the one member.
    pub cost: Option<i64>,
    /// What Meta charges for, whenever it says anything about the cost.
    pub counted_as: Option<String>,
    /// Meta's id of the template it made of a message that was written without one.
    pub made_template: Option<String>,
    /// Why it failed: Meta's number, the words, and when it may be tried again.
    pub error: Option<i32>,
    pub why: Option<String>,
    pub try_again_at: Option<i64>,
    /// Until when everything to them is free.
    pub free_until: Option<i64>,
}

pub(super) async fn came(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
    status: &WhatsAppStatus,
) -> anyhow::Result<WhatsAppTaken> {
    let mut found = by_meta_id::<WhatsAppMessage>(&mut *conn, &status.meta_id, true).await?;
    if let (None, Some(id)) = (&found, &status.id) {
        let own = get::<WhatsAppMessage>(&mut *conn, std::slice::from_ref(id), true).await?;
        found = own.filter(|own| own.number == report.who.number && own.meta_id.is_none());
    }
    let Some(before) = found else {
        // Meta also tells that a message is pinned in a group, under an id of its own.
        let pinned = report.who.is_group && status.state == "accepted" && status.id.is_none();
        return Ok(match pinned {
            true => WhatsAppTaken::Same,
            false => WhatsAppTaken::Unknown,
        });
    };
    let mut message = before.clone();
    message.meta_id = Some(status.meta_id.clone());
    message.cost = status.cost.or(before.cost);
    message.counted_as = status.counted_as.clone().or(message.counted_as);
    if before.template.is_none() {
        message.made_template = status.made_template.clone().or(message.made_template);
    }
    let (mut state, at) = (status.state.as_str(), report.at);
    if state != "accepted"
        && let Some(member) = people::member(&mut *conn, report).await?
    {
        let members = &mut message.members.0;
        got_to(members, &member, state, at);
        if status.counted_as.is_some() {
            costs(members, &member, status.cost);
            message.cost = all_costs(members);
        }
        let people = people::members(&mut *conn, &before.chat).await?;
        state = all(&message.members.0, people);
    }
    if state == "played" {
        let played = message.played_at.map_or(at, |known| known.min(at));
        message.played_at = Some(played);
        state = "read";
    }
    if move_on(&mut message, state, at) && state == "failed" {
        message.error = status.error;
        message.why = status.why.clone();
        message.try_again_at = status.try_again_at;
    }
    save(
        &mut *conn,
        std::slice::from_ref(&before.id),
        &before,
        &message,
    )
    .await?;
    let known = known_now(&mut *conn, &before.chat, report).await?;
    let free = match status.free_until {
        Some(until) => news::free(conn, &before.chat, at, until).await?,
        None => false,
    };
    if message != before {
        return Ok(WhatsAppTaken::Moved(message.into()));
    }
    Ok(WhatsAppTaken::changed(&before.chat, known || free))
}

/// Fills in Meta's id of somebody the business only knew by phone number.
async fn known_now(
    conn: &mut PgConnection,
    chat: &str,
    report: &WhatsAppReport,
) -> anyhow::Result<bool> {
    let Some(meta_id) = report.who.meta_id.as_ref().filter(|_| !report.who.is_group) else {
        return Ok(false);
    };
    let filled = sqlx::query(
        "UPDATE whatsapp.chats c SET meta_id = $2 \
          WHERE c.id = $1 AND c.meta_id IS NULL \
            AND NOT EXISTS (SELECT 1 FROM whatsapp.chats other \
                             WHERE other.number = c.number AND other.meta_id = $2)",
    )
    .bind(chat)
    .bind(meta_id)
    .execute(conn)
    .await
    .context("fill in Meta's id of somebody")?;
    Ok(filled.rows_affected() > 0)
}

/// Notes on a message in a group how far it got with one member.
fn got_to(members: &mut Vec<Value>, member: &Named, state: &str, at: i64) {
    let moment = match state {
        "delivered" => "delivered_at",
        "read" | "played" => "read_at",
        _ => return,
    };
    let noted = of_member(members, member);
    let first = noted[moment].as_i64().map_or(at, |known| known.min(at));
    noted[moment] = first.into();
}

/// Notes on a message in a group what it cost for one member, as far as Meta says.
fn costs(members: &mut Vec<Value>, member: &Named, cost: Option<i64>) {
    of_member(members, member)["cost"] = json!(cost);
}

/// What a message in a group cost for everybody together. Nothing as soon as Meta doesn't say it
/// for one of them.
fn all_costs(members: &[Value]) -> Option<i64> {
    let told = members.iter().filter_map(|member| member.get("cost"));
    told.map(Value::as_i64).sum()
}

/// What is noted on a message in a group about one member.
fn of_member<'a>(members: &'a mut Vec<Value>, member: &Named) -> &'a mut Value {
    let place = members.iter().position(|known| known["who"] == *member.who);
    let place = place.unwrap_or_else(|| {
        members.push(json!({ "who": member.who, "person": member.name }));
        members.len() - 1
    });
    &mut members[place]
}

/// How far a message got with everybody in the group.
fn all(members: &[Value], people: i64) -> &'static str {
    let with = |moments: &[&str]| {
        let got = |member: &&Value| moments.iter().any(|moment| member[*moment].is_i64());
        members.iter().filter(got).count() as i64 >= people.max(1)
    };
    match (with(&["read_at"]), with(&["delivered_at", "read_at"])) {
        (true, _) => "read",
        (_, true) => "delivered",
        _ => "accepted",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_in_a_group_got_as_far_as_with_everybody() {
        let member = |who: &str| Named {
            who: who.to_string(),
            name: who.to_string(),
        };
        let mut members = Vec::new();
        got_to(&mut members, &member("a"), "read", 30);
        got_to(&mut members, &member("a"), "delivered", 20);
        assert_eq!(all(&members, 2), "accepted");
        got_to(&mut members, &member("b"), "delivered", 25);
        assert_eq!(all(&members, 2), "delivered");
        got_to(&mut members, &member("b"), "played", 40);
        got_to(&mut members, &member("b"), "read", 35);
        assert_eq!(all(&members, 2), "read");
        assert_eq!(members[1]["read_at"], 35);
    }

    #[test]
    fn a_message_in_a_group_is_free_when_it_is_for_everybody() {
        let member = |who: &str| Named {
            who: who.to_string(),
            name: String::new(),
        };
        let mut members = Vec::new();
        costs(&mut members, &member("a"), Some(0));
        got_to(&mut members, &member("b"), "delivered", 25);
        assert_eq!(all_costs(&members), Some(0));
        costs(&mut members, &member("b"), None);
        assert_eq!(all_costs(&members), None);
        costs(&mut members, &member("a"), Some(0));
        assert_eq!(all_costs(&members), None);
    }
}
