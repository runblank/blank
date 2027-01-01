//! Bringing Blank's groups in step with Meta: those it doesn't know are taken in, and about the
//! ones that still wait for something, or whose people were never read, Meta is asked how they
//! stand.

use std::{collections::HashSet, sync::Arc};

use anyhow::Context;
use blank_db::{
    Database, WhatsAppBy, WhatsAppGroup, WhatsAppGroupReport, WhatsAppGroupSaid as Said,
    WhatsAppMember, WhatsAppNumber,
};
use blank_whatsapp::events::{GroupAtMeta, wish_at_meta};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    came::{member, take_in},
    can_have, is_gone,
    members::{ASKED, IN},
    save::hand_over_photo,
};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        meta::{Meta, MetaError},
        templates::copy::why,
    },
};

/// How many groups or wishes to join are read at once, and the most parts that are read.
const AT_ONCE: u32 = 200;
const MOST_PARTS: usize = 100;

/// How long Meta may take for what it was asked, in seconds.
const LATE: i64 = 60 * 60;

/// Looks at the groups of a number, when it can have some.
pub(in crate::whatsapp) async fn look(shared: &Arc<Shared>, number: &WhatsAppNumber) {
    if !can_have(number) {
        return;
    }
    if let Err(error) = read(shared, number).await {
        shared
            .whatsapp
            .missed("the groups of a number were not read", &error);
    }
}

/// What is needed to look at the groups of one number.
struct Look<'a> {
    shared: &'a Arc<Shared>,
    db: Database,
    meta: Meta<'a>,
    number: &'a str,
    /// Since when Meta's answers are true.
    at: i64,
}

async fn read(shared: &Arc<Shared>, number: &WhatsAppNumber) -> anyhow::Result<()> {
    let (Some(account), Some(id), Some(db)) =
        (&number.account_id, &number.meta_id, shared.database())
    else {
        return Ok(());
    };
    let look = Look {
        shared,
        meta: Meta::of(shared, account).map_err(why)?,
        number: &number.name,
        at: unix_secs() as i64,
        db,
    };
    let at_meta = look.all(&format!("{id}/groups"), "/data/groups").await?;
    let at_meta: HashSet<&str> = at_meta
        .iter()
        .filter_map(|one| one["id"].as_str())
        .collect();
    let here = look.db.whatsapp_groups_of(look.number, false).await?;
    let waiting = look.db.whatsapp_groups_of(look.number, true).await?;
    let known: HashSet<&str> = here
        .iter()
        .filter_map(|row| row.meta_id.as_deref())
        .collect();

    // What is wrong with one of them doesn't keep the others from being looked at.
    let note = |looked: anyhow::Result<()>| {
        if let Err(error) = looked {
            shared.whatsapp.missed("a group was not read", &error);
        }
    };
    for id in at_meta.difference(&known) {
        note(look.unknown(id, &here).await);
    }
    for row in &here {
        match &row.meta_id {
            Some(id) if at_meta.contains(id.as_str()) => {
                let waits = waiting.iter().any(|waits| waits.id == row.id);
                if waits || row.people_read_at.is_none() {
                    note(look.again(id, row).await);
                }
            }
            _ => note(look.missing(row).await),
        }
    }
    Ok(())
}

impl Look<'_> {
    /// Every part of a list, which stands at `place` in Meta's answers.
    async fn all(&self, path: &str, place: &str) -> anyhow::Result<Vec<Value>> {
        let mut with = json!({ "limit": AT_ONCE });
        let mut all = Vec::new();
        for _ in 0..MOST_PARTS {
            let said = self.meta.ask(Method::GET, path, &with).await.map_err(why)?;
            let part = said.pointer(place).and_then(Value::as_array);
            all.extend_from_slice(part.context("Meta gave no list")?);
            if said["paging"]["next"].is_null() {
                return Ok(all);
            }
            with["after"] = said["paging"]["cursors"]["after"].clone();
        }
        anyhow::bail!("the list doesn't end")
    }

    async fn group(&self, id: &str) -> anyhow::Result<GroupAtMeta> {
        let with = json!({ "fields": GroupAtMeta::FIELDS });
        let said = self.meta.ask(Method::GET, id, &with).await.map_err(why)?;
        GroupAtMeta::read(&said).context("Meta said nothing that can be read")
    }

    /// Takes in what was found out about a group. Gives false when Blank doesn't know it.
    async fn found(
        &self,
        id: &str,
        request: Option<String>,
        at: i64,
        what: Said,
    ) -> anyhow::Result<bool> {
        let report = WhatsAppGroupReport {
            number: self.number.to_string(),
            meta_id: id.to_string(),
            request,
            at,
            what,
        };
        take_in(self.shared, &self.db, report).await
    }

    /// A group that Blank doesn't know, or that it had made and hasn't heard of since.
    async fn unknown(&self, id: &str, here: &[WhatsAppGroup]) -> anyhow::Result<()> {
        let by = WhatsAppBy::Blank;
        let gone = self.db.whatsapp_row_of_meta::<WhatsAppGroup>(by, id);
        if gone.await?.is_some() {
            return Ok(());
        }
        let found = self.group(id).await?;
        let path = format!("{id}/invite_link");
        let link = self.meta.ask(Method::GET, &path, &Value::Null).await;
        let link = link.map_err(why)?["invite_link"].take();
        let row = WhatsAppGroup {
            name: found.name.clone(),
            about: found.about.clone(),
            number: self.number.to_string(),
            state: "open".to_string(),
            state_at: found.made_at,
            link: link.as_str().map(str::to_string),
            approves: found.approved,
            meta_id: Some(id.to_string()),
            ..WhatsAppGroup::default()
        };
        let mut making = here.iter().filter(|row| row.state == "making");
        let asked = making.find(|row| row.name == found.name);
        let asked = asked.and_then(|row| row.request.clone());
        let made = || Said::Made(Box::new(row.clone()));
        if !self.found(id, asked, found.made_at, made()).await? {
            self.db.add_whatsapp_row(by, row.clone()).await?;
            self.found(id, None, found.made_at, made()).await?;
        }
        if found.closed {
            self.found(id, None, self.at, Said::Closed).await?;
        }
        self.everybody(id, &found).await
    }

    /// A group for which Meta hasn't told yet how something went, or whose people were never
    /// read.
    async fn again(&self, id: &str, row: &WhatsAppGroup) -> anyhow::Result<()> {
        let request = row.request.clone();
        if row.state == "deleting" {
            if row.state_at < self.at - LATE {
                let why = no_answer();
                let what = Said::NotDeleted { why };
                self.found(id, request, self.at, what).await?;
            }
            return Ok(());
        }
        let found = self.group(id).await?;
        let what = Said::Changed {
            name: Some(found.name.clone()),
            about: Some(found.about.clone()),
            photo: false,
            why: None,
        };
        self.found(id, request, self.at, what).await?;
        if found.closed != (row.state == "closed") {
            let what = if found.closed {
                Said::Closed
            } else {
                Said::OpenAgain
            };
            self.found(id, None, self.at, what).await?;
        }
        self.everybody(id, &found).await?;
        if row.new_photo.is_some() {
            hand_over_photo(self.shared, &self.db, row).await?;
        }
        Ok(())
    }

    /// A group that isn't in Meta's list.
    async fn missing(&self, row: &WhatsAppGroup) -> anyhow::Result<()> {
        let Some(id) = &row.meta_id else {
            if row.state_at < self.at - LATE {
                let (name, why) = (row.name.clone(), no_answer());
                let what = Said::NotMade { name, why };
                self.found("", row.request.clone(), self.at, what).await?;
            }
            return Ok(());
        };
        // It is asked for by itself once more, because deleting one can't be taken back.
        let said = self.meta.ask(Method::GET, id, &Value::Null).await;
        if said.is_err_and(|no| is_gone(&no)) {
            self.found(id, None, self.at, Said::Deleted).await?;
        }
        Ok(())
    }

    async fn everybody(&self, id: &str, found: &GroupAtMeta) -> anyhow::Result<()> {
        let mut all = Vec::new();
        for who in &found.people {
            all.push(WhatsAppMember {
                state: IN.to_string(),
                // Meta doesn't say since when.
                at: found.made_at,
                ..member(&self.db, who.clone()).await?
            });
        }
        if found.approved {
            let wishes = self.all(&format!("{id}/join_requests"), "/data").await?;
            for (who, wish, at) in wishes.iter().filter_map(wish_at_meta) {
                all.push(WhatsAppMember {
                    state: ASKED.to_string(),
                    at,
                    request: Some(wish),
                    ..member(&self.db, who).await?
                });
            }
        }
        let what = Said::Everybody(all);
        self.found(id, None, self.at, what).await.map(drop)
    }
}

/// What stands with something Meta never answered.
fn no_answer() -> String {
    MetaError::NoAnswer.refusal().why
}
