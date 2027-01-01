//! Sends people the link that lets them join a group: as a message to whoever wrote in the last
//! 24 hours, and to the others with Meta's own template for it.

use blank_core::Filter;
use blank_db::{
    WhatsAppBy, WhatsAppFind, WhatsAppGroup, WhatsAppMember, WhatsAppMessage, WhatsAppTemplate,
};
use blank_whatsapp::{
    Charge, Content, GroupNews, Money, Refusal, SendGroupLink, SentLinks, TAKES_GROUP, Template,
    group_link_text,
    refusals::groups::{full, link_in_review, places_left, was_removed},
    rules::{self, groups::MOST_PEOPLE},
};
use reqwest::Method;
use serde_json::json;

use super::{
    people::{count_people, too_many_people},
    person::news_line,
    put,
    stands::Stands,
    whom::{Whom, no_chat},
};
use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    groups::{Group, refusal, told},
    meta::MetaError,
    prices::PriceList,
    reading,
    save_number::at_meta,
    templates,
};

/// Somebody the link goes to.
struct To {
    whom: Whom,
    /// They didn't write in the last 24 hours, so only the template gets through.
    by_template: bool,
    mark: u64,
}

/// What everybody gets is made from.
struct Link {
    group: Group,
    stands: Stands,
    template: Option<(WhatsAppTemplate, Template)>,
    /// A new one is made first.
    new: bool,
}

pub(in crate::whatsapp) async fn send_group_link(
    work: &Work,
    with: SendGroupLink,
    step: Step,
) -> Answer<SendGroupLink> {
    let row = work
        .db
        .whatsapp_template_taking(WhatsAppBy::Blank, TAKES_GROUP);
    let template = row.await.map_err(broke)?.map(|row| {
        let template = templates::template(&row);
        (row, template)
    });
    let mut link = Link {
        group: Group::find(work, &with.group).await?,
        stands: Stands::now(work).await?,
        template,
        new: with.new_link,
    };
    let number = link.stands.of_number(&link.group.number).into_iter();
    let mut found: Vec<Refusal> = number.map(|(_, why)| why).collect();
    found.extend(link.group.over(&link.stands));
    if with.to.is_empty() && !with.new_link {
        found.push(Refusal::empty("to", rules::EMPTY));
    }
    let (to, wrong) = link.people(work, &with.to).await?;
    found.extend(wrong);
    let inside = usize::try_from(link.group.row.people).unwrap_or_default();
    match MOST_PEOPLE.saturating_sub(inside) {
        0 if !with.to.is_empty() => found.push(full()),
        places if to.len() > places => found.push(places_left(places).warning()),
        _ => {}
    }
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let names: Vec<String> = to.iter().map(|to| to.whom.name()).collect();
        let would = json!({
            "group": link.group.row.name,
            "to": names,
            "number": link.group.number.name,
            "cost": link.cost(work, &to).await?,
        });
        return Ok((Came::Would(would), warned));
    }

    link.group.made(work).await?;
    if link.new {
        link.another(work).await?;
    }
    let sent = link.send(work, &to).await?;
    let stand = sent.into_iter().map(|row| put::stands(work, row));
    let (mut messages, mut warned) = (Vec::new(), warned);
    for stands in futures_util::future::join_all(stand).await {
        let (row, more) = stands?;
        messages.push(row.id);
        warned.extend(more);
    }
    Ok((Came::Done(SentLinks { messages }), warned))
}

impl Link {
    /// Who gets it, each once, and what stands in the way of it with each.
    async fn people(
        &self,
        work: &Work,
        named: &[String],
    ) -> Result<(Vec<To>, Vec<Refusal>), Vec<Refusal>> {
        let (mut all, mut wrong): (Vec<To>, _) = (Vec::new(), Vec::new());
        let removed = removed(work, &self.group.row).await?;
        for (place, named) in named.iter().enumerate() {
            let at = |no: Refusal| Refusal {
                at: Some(format!("to.{place}")),
                ..no
            };
            let whom = match Whom::find(work, named, Some(&self.group.number.name)).await {
                Ok(whom) if whom.chat.is_group => {
                    wrong.push(at(no_chat("to")));
                    continue;
                }
                Ok(whom) => whom,
                Err(no) => {
                    wrong.extend(no.into_iter().map(at));
                    continue;
                }
            };
            if all.iter().any(|to| to.whom.who() == whom.who()) {
                continue;
            }
            let by_template = !self.stands.open(&whom.chat);
            let mark = put::mark(&whom, &(&self.group.row.id, self.new));
            let mut no = self.stands.of_chat(&whom);
            let is = |one: &Option<String>, other: &Option<String>| one.is_some() && one == other;
            if removed.iter().any(|gone| {
                is(&gone.phone, &whom.chat.phone) || is(&gone.meta_id, &whom.chat.meta_id)
            }) {
                no.push(was_removed());
            }
            if by_template {
                no.extend(self.no_template());
                no.extend(too_many_people(work, &self.stands, &whom).await?);
            }
            no.extend(work.shared.whatsapp.sent.knows(work, mark));
            wrong.extend(no.into_iter().map(at));
            all.push(To {
                whom,
                by_template,
                mark,
            });
        }
        Ok((all, wrong))
    }

    /// Why nothing goes out with the template now.
    fn no_template(&self) -> Vec<Refusal> {
        match &self.template {
            Some((row, _)) if !matches!(row.state.as_str(), "in review" | "draft") => {
                let found = self.stands.of_template(row).into_iter();
                found.map(|(_, why)| why).collect()
            }
            _ => vec![link_in_review(&self.group.number.name)],
        }
    }

    /// What it costs about. Nothing when Blank doesn't know Meta's price.
    async fn cost(&self, work: &Work, to: &[To]) -> Result<Option<Money>, Vec<Refusal>> {
        let prices = PriceList::now(&work.shared, &work.db).await;
        let (Some(prices), Some((_, template))) = (prices.map_err(broke)?, &self.template) else {
            return Ok(None);
        };
        // After an ad everything to them is free for a while.
        let costs =
            |to: &&To| to.by_template && self.stands.ahead(to.whom.chat.free_until).is_none();
        let who: Vec<_> = to
            .iter()
            .filter(costs)
            .map(|to| (to.whom.who(), 1))
            .collect();
        Ok(prices.sum(Charge::Template(template.category), &who))
    }

    /// Has Meta make another link. The one before stops working.
    async fn another(&mut self, work: &Work) -> Result<(), Vec<Refusal>> {
        let allowed = work.db.whatsapp_allows("whatsapp.groups", "UPDATE").await;
        if !allowed.map_err(broke)? {
            return Err(not_allowed());
        }
        let said = async {
            let (meta, _) = at_meta(work, &self.group.number)?;
            let group = self.group.row.meta_id.as_ref().ok_or(MetaError::NoKey)?;
            let with = json!({ "messaging_product": "whatsapp" });
            let path = format!("{group}/invite_link");
            let said = meta.ask(Method::POST, &path, &with).await?;
            let link = said["invite_link"].as_str().map(str::to_string);
            link.ok_or(MetaError::NoAnswer)
        };
        let link = said.await.map_err(|no| vec![refusal(&no)])?;
        let (by, id) = (WhatsAppBy::Blank, self.group.row.id.as_str());
        let keep = move |row: &mut WhatsAppGroup| row.link = Some(link);
        let row = work.db.change_whatsapp_row(by, &[id], keep).await;
        self.group.row = row.map_err(broke)?.ok_or_else(not_allowed)?;
        told(&work.shared, &self.group.row.id);
        Ok(())
    }

    /// Puts it into everybody's chat, and a line about that into the group's.
    async fn send(&self, work: &Work, to: &[To]) -> Result<Vec<WhatsAppMessage>, Vec<Refusal>> {
        let row = &self.group.row;
        let link = row.link.clone();
        let link = link.ok_or_else(|| vec![MetaError::NoAnswer.refusal()])?;
        let template = self.template.as_ref();
        let sent_before = &work.shared.whatsapp.sent;
        let mut sent = Vec::new();
        for To {
            whom,
            by_template,
            mark,
        } in to
        {
            sent_before.take(work, *mark)?;
            let of = template.map(|(_, template)| template);
            let content = Content::GroupLink {
                text: group_link_text(of, &whom.chat.person, &link),
                group: row.name.clone(),
                link: link.clone(),
                photo: row.photo.as_deref().map(reading::file_at),
                approved: row.approves,
                id: row.id.clone(),
            };
            let by = template.filter(|_| *by_template);
            let rows = put::put(work, whom, vec![content], |message| {
                message.template = by.map(|(row, _)| row.name.clone());
                message.language = by.map(|(row, _)| row.language.clone());
            });
            let rows = rows
                .await
                .inspect_err(|_| sent_before.forget(work, *mark))?;
            sent.extend(rows);
            if *by_template {
                count_people(work, whom).await;
            }
        }
        if !sent.is_empty() {
            let people = u32::try_from(sent.len()).unwrap_or(u32::MAX);
            let news = Content::GroupNews(GroupNews::LinkSent { people });
            let line = WhatsAppMessage {
                sent_by: work.name().await,
                login: Some(work.person.login().to_string()),
                by_agent: work.by != By::Hand,
                ..news_line(&row.id, &row.number, &news)
            };
            let added = work.db.add_whatsapp_row(WhatsAppBy::Blank, line).await;
            added.map_err(broke)?;
            told(&work.shared, &row.id);
        }
        Ok(sent)
    }
}

/// Who was removed from a group and can't come back by its link.
async fn removed(work: &Work, group: &WhatsAppGroup) -> Result<Vec<WhatsAppMember>, Vec<Refusal>> {
    let mut find = WhatsAppFind {
        count: 200,
        ..WhatsAppFind::default()
    };
    find.find.filters.push(Filter {
        column: "state".to_string(),
        keep: vec!["removed".to_string()],
        from: None,
        to: None,
    });
    let found = work.db.whatsapp_list(group.id.clone(), find).await;
    Ok(found.map_err(broke)?.rows)
}
