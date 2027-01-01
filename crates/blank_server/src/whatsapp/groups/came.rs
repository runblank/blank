//! What Meta tells about a group: the answer to what it was asked, or something that people did.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppGroup, WhatsAppGroupReport, WhatsAppGroupSaid as Said, WhatsAppMember,
};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    events::{GroupCame, GroupSaid, Trouble, Who},
    refusals::groups::of_meta,
};

use crate::{
    shared::Shared,
    whatsapp::{news, send::name_in_lists},
};

/// Takes in one thing Meta told about a group on this number. Gives false when Blank doesn't
/// know the group yet.
pub(in crate::whatsapp) async fn came(
    shared: &Arc<Shared>,
    db: &Database,
    number: &str,
    came: GroupCame,
) -> anyhow::Result<bool> {
    let report = WhatsAppGroupReport {
        number: number.to_string(),
        meta_id: came.group,
        request: came.request,
        at: came.at,
        what: said(db, came.said).await?,
    };
    let told = db.whatsapp_group_told(report).await?;
    if let Some(told) = told.as_ref().filter(|told| told.changed) {
        let parts = [Part::Groups, Part::Chats, Part::Messages];
        news::changed(shared, &parts, Some(&told.group.id));
    }
    Ok(told.is_some())
}

/// The same as the workspace takes it in.
async fn said(db: &Database, said: GroupSaid) -> anyhow::Result<Said> {
    Ok(match said {
        GroupSaid::Made {
            name,
            about,
            link,
            approved,
        } => Said::Made(Box::new(WhatsAppGroup {
            name,
            about,
            link,
            approves: approved,
            ..WhatsAppGroup::default()
        })),
        GroupSaid::NotMade { name, trouble } => Said::NotMade {
            name,
            why: words(trouble),
        },
        GroupSaid::Deleted => Said::Deleted,
        GroupSaid::NotDeleted(trouble) => Said::NotDeleted {
            why: words(trouble),
        },
        GroupSaid::Changed {
            name,
            about,
            photo,
            trouble,
        } => Said::Changed {
            name,
            about,
            photo,
            why: trouble.map(words),
        },
        GroupSaid::Closed => Said::Closed,
        GroupSaid::OpenAgain => Said::OpenAgain,
        GroupSaid::Joined(who) => Said::Joined(members(db, who).await?),
        GroupSaid::Asked(who, wish) => Said::Asked(WhatsAppMember {
            request: Some(wish),
            ..member(db, who).await?
        }),
        GroupSaid::TookItBack(who, wish) => Said::TookItBack(WhatsAppMember {
            request: Some(wish),
            ..member(db, who).await?
        }),
        GroupSaid::Went { who, removed, stay } => {
            let mut kept = Vec::new();
            for (who, trouble) in stay {
                kept.push(WhatsAppMember {
                    why: trouble.map(words),
                    ..member(db, who).await?
                });
            }
            Said::Went {
                who: members(db, who).await?,
                removed,
                stay: kept,
            }
        }
    })
}

/// Why Meta didn't do something, in Blank's words when it has some for this.
fn words(trouble: Trouble) -> String {
    of_meta(trouble.number).map_or(trouble.words, |no| no.why)
}

async fn members(db: &Database, who: Vec<Who>) -> anyhow::Result<Vec<WhatsAppMember>> {
    let mut all = Vec::new();
    for who in who {
        all.push(member(db, who).await?);
    }
    Ok(all)
}

/// Somebody in a group, called as the owner's lists have them, or else as they call themselves.
pub(super) async fn member(db: &Database, who: Who) -> anyhow::Result<WhatsAppMember> {
    let in_lists = match &who.phone {
        Some(phone) => name_in_lists(db, phone).await?,
        None => None,
    };
    let username = who.username.map(|username| format!("@{username}"));
    Ok(WhatsAppMember {
        person: in_lists.or(who.name).or(username).unwrap_or_default(),
        phone: who.phone,
        meta_id: who.id,
        ..WhatsAppMember::default()
    })
}
