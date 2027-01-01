//! What Meta tells about a group: the answer to what it was asked, or something that people did.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppGroup, WhatsAppGroupReport, WhatsAppGroupSaid as Said, WhatsAppMember,
};
use blank_whatsapp::{
    events::{GroupCame, GroupSaid, Trouble, Who},
    refusals::groups::of_meta,
};

use super::{save::hand_over_photo, told};
use crate::{shared::Shared, whatsapp::send::name_in_lists};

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
    take_in(shared, db, report).await
}

/// Takes in what Meta reports about a group. Gives false when Blank doesn't know it.
pub(super) async fn take_in(
    shared: &Arc<Shared>,
    db: &Database,
    report: WhatsAppGroupReport,
) -> anyhow::Result<bool> {
    let made = matches!(report.what, Said::Made(_));
    let Some(now) = db.whatsapp_group_told(report).await? else {
        return Ok(false);
    };
    if now.changed {
        told(shared, &now.group.id);
    }
    let group = now.group;
    if made && group.new_photo.is_some() && group.request.is_none() {
        let (shared, db) = (shared.clone(), db.clone());
        // The other news don't wait for Meta's answer.
        tokio::spawn(async move {
            if let Err(error) = hand_over_photo(&shared, &db, &group).await {
                let reason = error.root_cause().to_string();
                tracing::warn!(reason, "the photo of a group was not handed over");
            }
        });
    }
    Ok(true)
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
pub(super) fn words(trouble: Trouble) -> String {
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
