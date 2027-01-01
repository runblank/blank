//! WhatsApp groups and who is in them.

use blank_core::{Filter, SortBy};
use blank_db::{Database, WhatsAppBy, WhatsAppFind, WhatsAppGroup, WhatsAppMember};
use blank_protocol::{
    Failure,
    whatsapp::{
        Group, GroupLine, GroupState, LinkPeopleOf, LinkPerson, ListOf, Listed, MOST_ROWS, Member,
    },
};
use blank_whatsapp::TAKES_GROUP;

use super::{failed, file_at, find, listed};

/// A part of the list of groups.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<GroupLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppGroup>((), find(asked));
    let part = part.await.map_err(failed)?;
    let mut asked = Vec::new();
    for group in &part.rows {
        // Nobody asks to join a group that lets everybody in.
        asked.push(match group.approves {
            true => people(db, &group.id, "asked to join", 0).await?.total,
            false => 0,
        });
    }
    let mut asked = asked.into_iter();
    Ok(listed(part, |group| {
        line(&group, asked.next().unwrap_or_default())
    }))
}

fn line(group: &WhatsAppGroup, asked: u64) -> GroupLine {
    let at = group.state_at;
    GroupLine {
        id: group.id.clone(),
        name: group.name.clone(),
        number: group.number.clone(),
        state: match group.state.as_str() {
            "open" | "deleting" => GroupState::Open,
            "deleted" => GroupState::Deleted { at },
            "closed" => GroupState::Closed { at },
            "failed" => GroupState::Failed {
                why: group.why.clone().unwrap_or_default(),
            },
            _ => GroupState::Making,
        },
        people: group.people.try_into().unwrap_or_default(),
        asked: asked.try_into().unwrap_or(u32::MAX),
    }
}

/// The people of a group who stand like this, the longest first, and who asked last first.
async fn people(
    db: &Database,
    group: &str,
    state: &str,
    count: u64,
) -> Result<Listed<Member>, Failure> {
    let mut asked = WhatsAppFind {
        count,
        ..WhatsAppFind::default()
    };
    asked.find.sort = (state == "asked to join").then(|| SortBy {
        column: "at".to_string(),
        descending: true,
    });
    asked.find.filters.push(Filter {
        column: "state".to_string(),
        keep: vec![state.to_string()],
        from: None,
        to: None,
    });
    let part = db.whatsapp_list::<WhatsAppMember>(group.to_string(), asked);
    Ok(listed(part.await.map_err(failed)?, |member| Member {
        id: member.place.to_string(),
        person: member.person,
        phone: member.phone,
        at: member.at,
        waits: member.waits.is_some(),
        why: member.why,
    }))
}

/// One group by its id, when it is there.
pub(in crate::whatsapp) async fn one(db: &Database, id: String) -> Result<Option<Group>, Failure> {
    let group = db.whatsapp_row::<WhatsAppGroup>(WhatsAppBy::Person, &[&id]);
    let Some(group) = group.await.map_err(failed)? else {
        return Ok(None);
    };
    let members = people(db, &id, "in", MOST_ROWS).await?;
    let asked = people(db, &id, "asked to join", MOST_ROWS).await?;
    let link = db.whatsapp_template_taking(WhatsAppBy::Person, TAKES_GROUP);
    let link = link.await.map_err(failed)?;
    Ok(Some(Group {
        line: line(&group, asked.total),
        about: group.about,
        photo: group.photo.as_deref().map(file_at),
        link: group.link.filter(|_| group.state == "open"),
        approved: group.approves,
        can_write_until: group.can_write_until,
        waits: group.request.is_some(),
        why: group.why,
        // One that Meta paused or rejected is not being checked any more.
        link_in_review: link.is_none_or(|link| link.state == "in review"),
        members: members.rows,
        asked: asked.rows,
    }))
}

/// A part of the people who can get the link to a group.
pub(in crate::whatsapp) async fn link_people(
    db: &Database,
    asked: LinkPeopleOf,
) -> Result<Listed<LinkPerson>, Failure> {
    let LinkPeopleOf { group, list } = asked;
    let search = list.find.search.as_deref();
    let part = db.whatsapp_link_people(&group, search, list.from, list.count);
    Ok(listed(part.await.map_err(failed)?, |found| LinkPerson {
        person: found.person,
        phone: found.phone,
        wrote_at: found.wrote_at,
    }))
}
