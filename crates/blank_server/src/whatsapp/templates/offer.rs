//! What is set for one offer beside its words: what Meta may change in it, and the most that one
//! delivery may cost. Meta takes both without another review.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{ButtonKind, Category, HighestPrice, OfferChanges, Refusal, Template};
use reqwest::Method;
use serde_json::{Map, Value};

use super::{named, row};
use crate::{
    shared::unix_secs,
    whatsapp::{
        files::wont_work,
        functions::{Work, broke, not_allowed},
        meta::{Meta, MetaError},
        news,
    },
};

/// What is set anew. What is missing stays as it is.
#[derive(Clone, Default, PartialEq)]
pub(in crate::whatsapp) struct OfferSetting {
    pub(in crate::whatsapp) changes: Option<OfferChanges>,
    /// A price, or nothing in its place for Meta's own one.
    pub(in crate::whatsapp) price: Option<Option<HighestPrice>>,
}

impl OfferSetting {
    /// What makes `after` out of a template that Meta has, or out of none. What nobody chose for
    /// it is as `usual`. Only offers have any of it.
    pub(super) fn between(
        before: Option<&Template>,
        after: &Template,
        usual: OfferChanges,
    ) -> Self {
        if after.category != Category::Marketing {
            return OfferSetting::default();
        }
        let changes = before.and_then(|before| before.changes).unwrap_or(usual);
        let price = before.and_then(|before| before.highest_price.as_ref());
        let same = match (price, &after.highest_price) {
            (Some(before), Some(after)) => before.is_same(after),
            (before, after) => before.is_none() && after.is_none(),
        };
        OfferSetting {
            changes: after.changes.filter(|after| *after != changes),
            price: (!same).then(|| after.highest_price.clone()),
        }
    }

    /// Whether it is everything that makes `after` out of `before`. Then Meta doesn't have to
    /// review it.
    pub(super) fn is_all(&self, before: &Template, after: &Template) -> bool {
        *self != OfferSetting::default() && self.set(before.clone()) == *after
    }

    /// Whether it sets a price, for which the business needs a signed agreement with Meta.
    pub(super) fn has_price(&self) -> bool {
        matches!(self.price, Some(Some(_)))
    }

    /// Puts it into what Meta is asked with.
    pub(super) fn put(&self, with: &mut Map<String, Value>) {
        if let Some(changes) = self.changes {
            with.insert(OfferChanges::AT_META.to_string(), changes.for_meta());
        }
        if let Some(price) = &self.price {
            let price = price.as_ref().and_then(HighestPrice::for_meta);
            let price = price.unwrap_or_else(HighestPrice::none_for_meta);
            with.insert(HighestPrice::AT_META.to_string(), price);
        }
    }

    /// Only what the template doesn't have yet.
    fn new_for(&self, template: &Template) -> Self {
        let price = self.price.clone();
        OfferSetting {
            changes: self
                .changes
                .filter(|changes| template.changes != Some(*changes)),
            price: price.filter(|price| *price != template.highest_price),
        }
    }

    fn set(&self, mut template: Template) -> Template {
        template.changes = self.changes.or(template.changes);
        if let Some(price) = &self.price {
            template.highest_price.clone_from(price);
        }
        template
    }
}

/// An offer in every language it is in.
pub(in crate::whatsapp) async fn offers_named(
    work: &Work,
    name: &str,
) -> Result<Vec<WhatsAppTemplate>, Vec<Refusal>> {
    let of_field = |no: Refusal| Refusal {
        at: Some("template".to_string()),
        ..no
    };
    let found = named(work, name, None).await;
    let mut found = found.map_err(|no| no.into_iter().map(of_field).collect::<Vec<_>>())?;
    found.retain(|row| Category::named(&row.category) == Some(Category::Marketing));
    match found.is_empty() {
        true => Err(vec![wont_work("template", name)]),
        false => Ok(found),
    }
}

/// How an offer is set now.
pub(in crate::whatsapp) fn offer_of(
    row: &WhatsAppTemplate,
) -> (Option<OfferChanges>, Option<HighestPrice>) {
    let template = row::template(row);
    (template.changes, template.highest_price)
}

/// The addresses behind the buttons of a template.
pub(in crate::whatsapp) fn links_of(row: &WhatsAppTemplate) -> Vec<String> {
    let buttons = row::template(row).buttons.into_iter();
    let links = buttons.filter(|button| button.kind == ButtonKind::Website);
    links.map(|button| button.value).collect()
}

/// Sets it here and then at Meta, and puts it back when Meta says no.
pub(in crate::whatsapp) async fn set_offer(
    work: &Work,
    before: &WhatsAppTemplate,
    setting: &OfferSetting,
) -> Result<WhatsAppTemplate, Vec<Refusal>> {
    let for_meta = setting.new_for(&row::template(before));
    if for_meta == OfferSetting::default() && before.edit.is_none() {
        return Ok(before.clone());
    }
    let key = [before.name.as_str(), before.language.as_str()];
    let (new, now) = (setting.clone(), unix_secs() as i64);
    let begin = move |row: &mut WhatsAppTemplate| {
        let template = new.set(row::template(row));
        row::write(row, &template);
        // What waits for its review must not bring the old price back.
        let edit = row::edit(row).map(|edit| new.set(edit));
        let edit = edit.filter(|edit| *edit != template);
        row.edit = edit.map(|edit| row::object(&edit));
        row.edited_at = now;
    };
    let begun = work.db.change_whatsapp_row(WhatsAppBy::Person, &key, begin);
    let begun = begun.await.map_err(broke)?.ok_or_else(not_allowed)?;
    let told = tell(work, before, &for_meta).await;
    if told.is_err() {
        let (begun, before) = (begun.clone(), before.clone());
        let back = move |row: &mut WhatsAppTemplate| {
            if (&row.content, &row.edit) == (&begun.content, &begun.edit) {
                row.content = before.content;
                row.edit = before.edit;
                row.edited_at = before.edited_at;
            }
        };
        let back = work.db.change_whatsapp_row(WhatsAppBy::Blank, &key, back);
        back.await.map_err(broke)?;
    }
    news::changed(&work.shared, &[Part::Templates], None);
    told.map_err(|no| vec![no.refusal()])?;
    Ok(begun)
}

/// Tells Meta, unless it doesn't have the template yet. Then it goes along with that.
async fn tell(
    work: &Work,
    row: &WhatsAppTemplate,
    setting: &OfferSetting,
) -> Result<(), MetaError> {
    let Some(id) = &row.meta_id else {
        return Ok(());
    };
    if *setting == OfferSetting::default() {
        return Ok(());
    }
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(|_| MetaError::NotReached)?;
    let meta = Meta::of(&work.shared, &account.ok_or(MetaError::NoKey)?.id)?;
    let mut with = Map::new();
    setting.put(&mut with);
    meta.ask(Method::POST, id, &with.into()).await.map(drop)
}
