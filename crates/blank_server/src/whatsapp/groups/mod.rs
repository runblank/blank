//! Groups: what Meta tells about them, and what a person or an agent does with them. Most of
//! what Meta is asked it does later, and then it tells how that went.

use std::sync::Arc;

use blank_core::Filter;
use blank_db::{Database, WHATSAPP_ASKED, WhatsAppBy, WhatsAppFind, WhatsAppGroup, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Refusal,
    refusals::groups::{number_has_none, of_meta},
};
use serde_json::Value;

use super::{
    functions::{By, Work, broke},
    links,
    meta::MetaError,
    news,
    send::{LONGEST_WAIT, LOOKS_EVERY, Stands, Stops},
};
use crate::shared::Shared;

mod came;
mod delete;
mod look;
mod members;
mod save;

pub(super) use came::came;
use came::words;
pub(super) use delete::delete_group;
pub(super) use look::look;
pub(super) use members::{change_members, who_are};
pub(super) use save::save_group;

/// What an agent can name a group by.
const NAMES: &str = "the group's id, from whatsapp.groups";

/// A group and the number it is on.
pub(super) struct Group {
    pub(super) row: WhatsAppGroup,
    pub(super) number: WhatsAppNumber,
}

impl Group {
    /// Finds a group by its id, or by a name that only one has. One that is open goes before
    /// those that are not any more.
    pub(super) async fn find(work: &Work, named: &str) -> Result<Group, Vec<Refusal>> {
        let (named, by) = (named.trim(), WhatsAppBy::Person);
        let by_id = work.db.whatsapp_row::<WhatsAppGroup>(by, &[named]).await;
        let row = match by_id.map_err(broke)? {
            Some(row) => row,
            None => {
                let mut find = WhatsAppFind {
                    count: 10,
                    ..WhatsAppFind::default()
                };
                find.find.filters.push(Filter {
                    column: "name".to_string(),
                    keep: vec![named.to_string()],
                    from: None,
                    to: None,
                });
                let found = work.db.whatsapp_list::<WhatsAppGroup>((), find).await;
                the_one(named, found.map_err(broke)?.rows)?
            }
        };
        let number = links::number(work, &row.number).await?;
        Ok(Group { row, number })
    }

    /// What stops everything that Meta could be asked about the group.
    fn in_the_way(&self, stands: &Stands) -> Vec<Refusal> {
        let mut found = of_number(&self.number, stands);
        found.extend(self.over(stands));
        found
    }

    /// Why the group isn't one that somebody could join or write in.
    pub(super) fn over(&self, stands: &Stands) -> Vec<Refusal> {
        let mut found: Vec<Refusal> = stands.ended(&self.row).into_iter().collect();
        if self.row.state == "failed" {
            found.extend(self.row.why.clone().map(Refusal::new));
        }
        found.extend((!can_have(&self.number)).then(number_has_none));
        found
    }

    /// Waits until Meta has made the group, which takes a moment, and gives Meta's id of it.
    pub(super) async fn made(&mut self, work: &Work) -> Result<String, Vec<Refusal>> {
        let id = self.row.id.clone();
        self.row = heard(work, &id, |row| row.state != "making").await?;
        match (&self.row.meta_id, &self.row.why) {
            (Some(id), _) => Ok(id.clone()),
            (None, Some(why)) => Err(vec![Refusal::new(why.clone())]),
            (None, None) => Err(vec![MetaError::NoAnswer.refusal()]),
        }
    }
}

fn the_one(named: &str, mut found: Vec<WhatsAppGroup>) -> Result<WhatsAppGroup, Vec<Refusal>> {
    let ended = |row: &WhatsAppGroup| matches!(row.state.as_str(), "deleted" | "failed");
    if found.iter().any(|row| !ended(row)) {
        found.retain(|row| !ended(row));
    }
    if found.len() > 1 {
        let ids: Vec<&str> = found.iter().map(|group| group.id.as_str()).collect();
        let why = format!("There are several chats with {named}: {}.", ids.join(", "));
        return Err(vec![Refusal::at("group", why).next(NAMES)]);
    }
    let none = || {
        let none = Refusal::at("group", "There is no chat with this id.");
        vec![none.next(NAMES)]
    };
    found.pop().ok_or_else(none)
}

/// Whether Meta allows groups for a number: one with the blue tick that is not on a phone.
pub(super) fn can_have(number: &WhatsAppNumber) -> bool {
    number.blue_tick && !number.on_phone
}

/// What stops everything about the groups of a number.
fn of_number(number: &WhatsAppNumber, stands: &Stands) -> Vec<Refusal> {
    let found = stands.of_number(number).into_iter();
    let stopping = found.filter(|(stops, _)| matches!(stops, Stops::Locked | Stops::Disconnected));
    stopping.map(|(_, why)| why).collect()
}

/// Whether Meta doesn't know a group, or doesn't have it any more. It says so in two ways.
fn is_gone(no: &MetaError) -> bool {
    matches!(no, MetaError::No(no) if matches!((no.number, no.sub), (131_041, _) | (100, Some(33))))
}

/// Meta's no about a group, in Blank's words when it has some for this.
pub(super) fn refusal(no: &MetaError) -> Refusal {
    let known = match no {
        MetaError::No(no) => of_meta(no.number),
        _ => None,
    };
    known.unwrap_or_else(|| no.refusal())
}

/// Says that a group changed, to everybody who sees it.
pub(super) fn told(shared: &Arc<Shared>, group: &str) {
    let parts = [Part::Groups, Part::Chats, Part::Messages];
    news::changed(shared, &parts, Some(group));
}

/// Keeps on a group what Meta said to what it does later: its id of that, or that it won't.
/// Then `back` makes the group what it was. What Meta told meanwhile is newer.
async fn answered(
    db: &Database,
    group: &str,
    said: &Result<Value, MetaError>,
    back: impl FnOnce(&mut WhatsAppGroup) + Send + 'static,
) -> anyhow::Result<()> {
    let id = match said {
        Ok(said) => said["request_id"].as_str().map(str::to_string),
        // It may do it all the same, and then it says so.
        Err(MetaError::NoAnswer) => return Ok(()),
        Err(_) => None,
    };
    let no = said.is_err();
    let keep = move |row: &mut WhatsAppGroup| {
        if row.request.as_deref() != Some(WHATSAPP_ASKED) {
            return;
        }
        if no {
            row.request = None;
            back(row);
        } else if id.is_some() {
            row.request = id;
        }
    };
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[group], keep);
    kept.await.map(drop)
}

/// Waits for a while until a group stands like this, and gives it as it is then.
async fn heard(
    work: &Work,
    id: &str,
    done: impl Fn(&WhatsAppGroup) -> bool,
) -> Result<WhatsAppGroup, Vec<Refusal>> {
    let begun = tokio::time::Instant::now();
    loop {
        let row = work.db.whatsapp_row(WhatsAppBy::Person, &[id]).await;
        let Some(row) = row.map_err(broke)? else {
            return Err(vec![MetaError::NoAnswer.refusal()]);
        };
        if done(&row) || begun.elapsed() >= LONGEST_WAIT {
            return Ok(row);
        }
        tokio::time::sleep(LOOKS_EVERY).await;
    }
}

/// How a change of a group went: at once for somebody who sees the group, and for an agent
/// once Meta told it.
async fn went(work: &Work, row: WhatsAppGroup) -> Result<WhatsAppGroup, Vec<Refusal>> {
    match work.by {
        By::Hand => Ok(row),
        By::Agent { .. } => heard(work, &row.id, |row| row.request.is_none()).await,
    }
}
