//! What Meta reports about groups: that one is made, changed, closed or deleted, and who joins
//! and leaves.

use anyhow::Context;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgConnection};

use super::members::{self, ASKED, IN, LEFT, REMOVED, TOOK_IT_BACK, TURNED_AWAY};
use super::people;
use crate::Database;
use crate::whatsapp::kept::{add_many, save, select};
use crate::whatsapp::{
    Stored, WhatsAppBy, WhatsAppGroup, WhatsAppMember, WhatsAppMessage, WhatsAppRow, write,
};

/// What stands as the request of a group until Meta gave an id for it.
pub const WHATSAPP_ASKED: &str = "asked";

/// The kind of a line about the group itself.
const GROUP_NEWS: &str = "group_news";

/// One thing Meta reports about a group. It has no `Debug`, because of the names and phone
/// numbers in it.
#[derive(Clone)]
pub struct WhatsAppGroupReport {
    /// The number of the business it is on.
    pub number: String,
    /// Meta's id of the group.
    pub meta_id: String,
    /// Meta's id of what it was asked, when this is the answer.
    pub request: Option<String>,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    pub what: WhatsAppGroupSaid,
}

#[derive(Clone)]
pub enum WhatsAppGroupSaid {
    /// It is made: its name, what it is for, its link, and whether each person is approved.
    Made(Box<WhatsAppGroup>),
    /// Meta didn't make the group with this name, and why.
    NotMade {
        name: String,
        why: String,
    },
    Deleted,
    NotDeleted {
        why: String,
    },
    /// What is different now, and why the rest isn't.
    Changed {
        name: Option<String>,
        about: Option<String>,
        photo: bool,
        why: Option<String>,
    },
    /// WhatsApp closed it, or opened it again.
    Closed,
    OpenAgain,
    Joined(Vec<WhatsAppMember>),
    /// Somebody wants to join. `request` of them is Meta's id of that.
    Asked(WhatsAppMember),
    /// They no longer want to.
    TookItBack(WhatsAppMember),
    /// The business turned them away.
    TurnedAway(WhatsAppMember),
    /// They left or were removed. `stay` are the ones Meta didn't remove, each with why.
    Went {
        who: Vec<WhatsAppMember>,
        removed: bool,
        stay: Vec<WhatsAppMember>,
    },
    /// Everybody who is in it or wants to be, when Meta was asked for them: each with how they
    /// stand and since when.
    Everybody(Vec<WhatsAppMember>),
}

/// A group as it is now that Meta told something about it.
#[derive(Clone, PartialEq)]
pub struct WhatsAppGroupTold {
    pub group: WhatsAppGroup,
    /// Something about it or its people is different than before.
    pub changed: bool,
}

impl Database {
    /// Takes in what Meta reports about a group. Gives nothing for one that Blank doesn't know,
    /// or not yet.
    pub fn whatsapp_group_told(
        &self,
        report: WhatsAppGroupReport,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppGroupTold>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let Some(before) = find(&mut *conn, &report).await? else {
                    return Ok(None);
                };
                let mut group = before.clone();
                let what = hear(&mut group, &report);
                let key = std::slice::from_ref(&before.id);
                save(&mut *conn, key, &before, &group).await?;
                let mut changed = group != before;
                if let Some(what) = what {
                    changed |= line(&mut *conn, &group, report.at, (what, None)).await?;
                }
                changed |= people_of(&mut *conn, &group, &report).await?;
                Ok(Some(WhatsAppGroupTold { group, changed }))
            })
            .await
        })
    }
}

/// The group by Meta's id of it. One that is being made has none yet and is found by what Meta
/// was asked, or by its name when Meta was quicker with its news than with its answer.
async fn find(
    conn: &mut PgConnection,
    report: &WhatsAppGroupReport,
) -> anyhow::Result<Option<WhatsAppGroup>> {
    let name = match &report.what {
        WhatsAppGroupSaid::Made(group) => Some(&group.name),
        WhatsAppGroupSaid::NotMade { name, .. } => Some(name),
        _ => None,
    };
    let sql = format!(
        "SELECT {} FROM whatsapp.groups t \
          WHERE t.number = $1 AND (t.meta_id = $2 \
                OR $4 IS NOT NULL AND t.meta_id IS NULL AND t.state = 'making' \
                   AND (t.request = $3 OR t.request = 'asked' AND t.name = $4)) \
          ORDER BY t.meta_id IS NULL, t.request = $3 DESC NULLS LAST, t.state_at \
          LIMIT 1 FOR UPDATE",
        select("t", WhatsAppGroup::COLUMNS)
    );
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(&report.number)
        .bind(&report.meta_id)
        .bind(&report.request)
        .bind(name)
        .fetch_optional(conn)
        .await
        .context("look for a group")
}

/// Takes in what is said about the group itself, and gives what the line in its chat says.
fn hear(group: &mut WhatsAppGroup, report: &WhatsAppGroupReport) -> Option<&'static str> {
    let at = report.at;
    let answers = group.request.is_some()
        && (group.request == report.request || group.request.as_deref() == Some(WHATSAPP_ASKED));
    let gone = group.state == "deleted";
    match &report.what {
        WhatsAppGroupSaid::Made(made) => {
            if group.state == "making" {
                stand(group, "open", at);
                group.meta_id = Some(report.meta_id.clone());
                group.name.clone_from(&made.name);
                group.about.clone_from(&made.about);
                group.link.clone_from(&made.link);
                group.approves = made.approves;
                // Its photo is still to come, because a group is made without one.
                (group.request, group.why) = (None, None);
            }
            return Some("made");
        }
        WhatsAppGroupSaid::NotMade { why, .. } => {
            if group.state == "making" {
                stand(group, "failed", at);
                answered(group, Some(why));
            }
        }
        WhatsAppGroupSaid::Deleted => {
            if !gone {
                stand(group, "deleted", at);
                answered(group, None);
            }
            return Some("deleted");
        }
        WhatsAppGroupSaid::NotDeleted { why } if answers => {
            if group.state == "deleting" {
                group.state = "open".to_string();
            }
            answered(group, Some(why));
        }
        WhatsAppGroupSaid::Changed {
            name,
            about,
            photo,
            why,
        } => {
            let late = group.changed_at > Some(at);
            if gone || late {
                return None;
            }
            group.changed_at = Some(at);
            group.name = name.clone().unwrap_or_else(|| group.name.clone());
            group.about = about.clone().unwrap_or_else(|| group.about.clone());
            if *photo {
                group.photo = group.new_photo.take().or(group.photo.take());
            }
            if answers {
                answered(group, why.as_ref());
            }
        }
        WhatsAppGroupSaid::Closed if !gone => {
            if at >= group.state_at {
                stand(group, "closed", at);
            }
            return Some("closed");
        }
        WhatsAppGroupSaid::OpenAgain if !gone && at >= group.state_at => {
            // Also when it stands open: that it was closed may be told later.
            stand(group, "open", at);
        }
        WhatsAppGroupSaid::Everybody(_) => {
            group.people_read_at = group.people_read_at.or(Some(at));
        }
        _ => {}
    }
    None
}

fn stand(group: &mut WhatsAppGroup, state: &str, at: i64) {
    group.state = state.to_string();
    group.state_at = at;
}

/// Nothing waits any more.
fn answered(group: &mut WhatsAppGroup, why: Option<&String>) {
    (group.request, group.new_photo) = (None, None);
    group.why = why.cloned();
}

/// Takes in what is said about people of the group.
async fn people_of(
    conn: &mut PgConnection,
    group: &WhatsAppGroup,
    report: &WhatsAppGroupReport,
) -> anyhow::Result<bool> {
    use WhatsAppGroupSaid as Said;
    let one = std::slice::from_ref;
    let (people, state, what) = match &report.what {
        Said::Joined(people) => (&people[..], IN, Some("joined")),
        Said::Asked(person) => (one(person), ASKED, None),
        Said::TookItBack(person) => (one(person), TOOK_IT_BACK, None),
        Said::TurnedAway(person) => (one(person), TURNED_AWAY, None),
        Said::Went { who, removed, .. } => match removed {
            true => (&who[..], REMOVED, Some("removed")),
            false => (&who[..], LEFT, Some("left")),
        },
        Said::Everybody(people) => return everybody(conn, group, report.at, people).await,
        _ => return Ok(false),
    };
    let mut changed = false;
    for told in people {
        let before = member(&mut *conn, group, told).await?;
        let (now, other) = stands_now(&mut *conn, &before, told, (state, report.at)).await?;
        changed |= other;
        if let Some(what) = what {
            changed |= line(&mut *conn, group, report.at, (what, Some(&now))).await?;
        }
    }
    if let Said::Went { stay, .. } = &report.what {
        for told in stay {
            let before = member(&mut *conn, group, told).await?;
            if before.place != 0 {
                let now = WhatsAppMember {
                    why: told.why.clone(),
                    waits: None,
                    ..before.clone()
                };
                changed |= keep(&mut *conn, &before, &now).await?;
            }
        }
    }
    Ok(changed)
}

/// Takes in that somebody stands like this since then, and gives them as they are now and whether
/// that is another way than before.
async fn stands_now(
    conn: &mut PgConnection,
    before: &WhatsAppMember,
    told: &WhatsAppMember,
    (state, since): (&str, i64),
) -> anyhow::Result<(WhatsAppMember, bool)> {
    let mut now = before.clone();
    members::stands(&mut now, state, since, told.request.as_deref());
    now.phone = now.phone.or_else(|| told.phone.clone());
    now.meta_id = now.meta_id.or_else(|| told.meta_id.clone());
    if now.person.is_empty() {
        now.person = people::called(&mut *conn, &now.number, told).await?;
    }
    let changed = keep(conn, before, &now).await?;
    Ok((now, changed))
}

/// Takes in how everybody stands at Meta. That isn't news for the group's chat, because Meta
/// doesn't say when they came and went.
async fn everybody(
    conn: &mut PgConnection,
    group: &WhatsAppGroup,
    at: i64,
    people: &[WhatsAppMember],
) -> anyhow::Result<bool> {
    let sql = format!(
        "SELECT {} FROM whatsapp.group_members t \
          WHERE t.group_id = $1 AND t.state IN ('in', 'asked to join') FOR UPDATE",
        select("t", WhatsAppMember::COLUMNS)
    );
    let mut rest: Vec<WhatsAppMember> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(&group.id)
        .fetch_all(&mut *conn)
        .await
        .context("read who is in a group")?;
    let mut changed = false;
    for told in people {
        let before = member(&mut *conn, group, told).await?;
        rest.retain(|one| one.place != before.place);
        let as_before =
            before.state == told.state && (told.state == IN || before.request == told.request);
        if as_before {
            // What Meta was asked about them, it didn't do.
            let now = WhatsAppMember {
                waits: None,
                ..before.clone()
            };
            changed |= keep(&mut *conn, &before, &now).await?;
            continue;
        }
        // Meta doesn't say since when somebody is in again.
        let again = told.state == IN && before.place != 0;
        let since = if again { at } else { told.at };
        let (_, other) = stands_now(&mut *conn, &before, told, (&told.state, since)).await?;
        changed |= other;
    }
    // Who came after Meta was asked isn't in its answer.
    for before in rest.iter().filter(|one| one.at < at) {
        let gone = if before.state == IN {
            LEFT
        } else {
            TOOK_IT_BACK
        };
        let (_, other) = stands_now(&mut *conn, before, before, (gone, at)).await?;
        changed |= other;
    }
    Ok(changed)
}

/// Somebody of a group as they stand here, or as they are named when they are new.
async fn member(
    conn: &mut PgConnection,
    group: &WhatsAppGroup,
    told: &WhatsAppMember,
) -> anyhow::Result<WhatsAppMember> {
    let sql = format!(
        "SELECT {} FROM whatsapp.group_members t \
          WHERE t.group_id = $1 AND (t.meta_id = $2 OR t.phone = $3) \
          ORDER BY t.meta_id = $2 DESC NULLS LAST LIMIT 1 FOR UPDATE",
        select("t", WhatsAppMember::COLUMNS)
    );
    let known: Option<WhatsAppMember> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(&group.id)
        .bind(&told.meta_id)
        .bind(&told.phone)
        .fetch_optional(conn)
        .await
        .context("look for somebody in a group")?;
    Ok(known.unwrap_or_else(|| WhatsAppMember {
        group_id: group.id.clone(),
        number: group.number.clone(),
        phone: told.phone.clone(),
        meta_id: told.meta_id.clone(),
        ..WhatsAppMember::default()
    }))
}

/// Writes down how somebody stands, and gives whether that is another way than before.
async fn keep(
    conn: &mut PgConnection,
    before: &WhatsAppMember,
    now: &WhatsAppMember,
) -> anyhow::Result<bool> {
    if before.place == 0 {
        add_many(conn, std::slice::from_ref(now), false).await?;
        return Ok(true);
    }
    save(conn, &[before.place.to_string()], before, now).await?;
    Ok(now != before)
}

/// Writes a line about the group into its chat, unless it stands there already.
async fn line(
    conn: &mut PgConnection,
    group: &WhatsAppGroup,
    at: i64,
    (what, who): (&str, Option<&WhatsAppMember>),
) -> anyhow::Result<bool> {
    let mut content = json!({ "kind": GROUP_NEWS, "what": what });
    let id = who.and_then(|who| who.meta_id.as_ref().or(who.phone.as_ref()));
    if let Some(who) = who {
        // Somebody without a name is called by their number, and may have one the next time.
        let name = match who.person.is_empty() {
            true => who.phone.clone().unwrap_or_default(),
            false => who.person.clone(),
        };
        content["person"] = name.into();
        content["who"] = json!(id);
    }
    let there: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM whatsapp.messages \
                         WHERE chat = $1 AND kind = $2 AND at = to_timestamp($3) \
                           AND content->>'what' = $4 \
                           AND content->>'who' IS NOT DISTINCT FROM $5)",
    )
    .bind(&group.id)
    .bind(GROUP_NEWS)
    .bind(at)
    .bind(what)
    .bind(id)
    .fetch_one(&mut *conn)
    .await
    .context("look for a line in the chat of a group")?;
    if there {
        return Ok(false);
    }
    let row = WhatsAppMessage {
        chat: group.id.clone(),
        number: group.number.clone(),
        // Only what goes out to them has a state.
        from_customer: true,
        kind: GROUP_NEWS.to_string(),
        at,
        content: Stored(content.as_object().cloned().unwrap_or_default()),
        ..WhatsAppMessage::default()
    };
    add_many(conn, &[row], false).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(at: i64, request: &str, what: WhatsAppGroupSaid) -> WhatsAppGroupReport {
        WhatsAppGroupReport {
            number: "Service".to_string(),
            meta_id: "g".to_string(),
            request: Some(request.to_string()).filter(|request| !request.is_empty()),
            at,
            what,
        }
    }

    fn group(state: &str, request: Option<&str>) -> WhatsAppGroup {
        WhatsAppGroup {
            name: "Harbor".to_string(),
            state: state.to_string(),
            state_at: 10,
            request: request.map(str::to_string),
            ..WhatsAppGroup::default()
        }
    }

    #[test]
    fn a_closed_group_stands_as_whatsapp_said_last() {
        let (closed, open) = (WhatsAppGroupSaid::Closed, WhatsAppGroupSaid::OpenAgain);
        let (closed, open) = (report(20, "", closed), report(30, "", open));
        for order in [[&closed, &open, &closed], [&open, &closed, &open]] {
            let mut row = group("open", None);
            for said in order {
                hear(&mut row, said);
            }
            assert_eq!((row.state.as_str(), row.state_at), ("open", 30));
        }
        let mut row = group("open", None);
        hear(&mut row, &report(40, "d", WhatsAppGroupSaid::Deleted));
        hear(&mut row, &report(50, "", WhatsAppGroupSaid::OpenAgain));
        hear(&mut row, &report(60, "", WhatsAppGroupSaid::Closed));
        assert_eq!((row.state.as_str(), row.state_at), ("deleted", 40));
    }

    #[test]
    fn an_older_name_does_not_come_back() {
        let named = |at, request, name: &str, why: Option<&str>| {
            let what = WhatsAppGroupSaid::Changed {
                name: Some(name.to_string()),
                about: None,
                photo: false,
                why: why.map(str::to_string),
            };
            report(at, request, what)
        };
        let mut row = group("open", Some("b"));
        hear(&mut row, &named(20, "a", "First", None));
        // Something else was asked meanwhile, and that still waits.
        assert_eq!((row.name.as_str(), row.request.is_some()), ("First", true));
        hear(&mut row, &named(30, "b", "Second", Some("no photo")));
        assert_eq!((row.request.as_ref(), row.why.is_some()), (None, true));
        hear(&mut row, &named(20, "a", "First", None));
        assert_eq!(row.name, "Second");
    }

    #[test]
    fn a_group_is_made_once() {
        let made = WhatsAppGroup {
            link: Some("one".to_string()),
            ..group("", None)
        };
        let made = report(20, "a", WhatsAppGroupSaid::Made(made.into()));
        let mut row = group("making", Some("asked"));
        hear(&mut row, &made);
        assert_eq!((row.state.as_str(), row.request.as_ref()), ("open", None));
        // A new link is there by the time Meta tells it once more.
        row.link = Some("two".to_string());
        hear(&mut row, &made);
        assert_eq!(row.link.as_deref(), Some("two"));
    }
}
