//! A campaign as its row keeps it, and what has to be there to send it.

use std::collections::{BTreeMap, BTreeSet};

use blank_core::{Filter, Json};
use blank_db::{
    Database, StoredObject, WhatsAppBy, WhatsAppCampaign, WhatsAppListColumns, WhatsAppNumber,
    WhatsAppTemplate,
};
use blank_protocol::whatsapp::{AudienceOf, TemplateOf};
use blank_whatsapp::{
    Refusal, ValueFrom,
    rules::values::{Takes, slots},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::{audience::Asked, chosen_by_meta};
use crate::whatsapp::templates;

/// What narrows the list.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Narrows {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    filters: Vec<Filter>,
}

/// People ticked or unticked by hand.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct ByHand {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    only: Vec<Json>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    leave_out: Vec<Json>,
}

/// What a campaign needs and isn't there any more, or not for this person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gone {
    List,
    Template,
    Number,
}

impl Gone {
    pub(super) fn why(self) -> Refusal {
        let (at, what) = match self {
            Gone::List => ("audience", "list"),
            Gone::Template => ("template", "template"),
            Gone::Number => ("from", "number"),
        };
        Refusal::at(at, format!("There is no such {what}.")).next("save_campaign with another one")
    }
}

fn read<T: DeserializeOwned + Default>(kept: &StoredObject) -> T {
    serde_json::from_value(Value::Object(kept.0.clone())).unwrap_or_default()
}

pub(super) fn object(value: &impl Serialize) -> StoredObject {
    match serde_json::to_value(value) {
        Ok(Value::Object(object)) => blank_db::Stored(object),
        _ => StoredObject::default(),
    }
}

/// The id of its list. One from before Blank kept it is found by its name.
async fn list_of(db: &Database, row: &WhatsAppCampaign) -> anyhow::Result<Option<String>> {
    if row.list_id.is_some() || row.list.is_none() {
        return Ok(row.list_id.clone());
    }
    let lists = db.whatsapp_list_columns().await?;
    let named = |list: &WhatsAppListColumns| row.list.as_ref() == Some(&list.name);
    Ok(lists.into_iter().find(named).map(|list| list.id))
}

/// Who it is for as it was saved, with an empty list while nobody is chosen. Nothing when its
/// list isn't there, or not for this person.
pub(in crate::whatsapp) async fn saved(
    db: &Database,
    row: &WhatsAppCampaign,
) -> anyhow::Result<Option<AudienceOf>> {
    let list = match list_of(db, row).await? {
        Some(list) => list,
        None if row.list.is_none() => String::new(),
        None => return Ok(None),
    };
    let (narrows, by_hand): (Narrows, ByHand) = (read(&row.filters), read(&row.by_hand));
    let template = row.template.clone().zip(row.language.clone());
    Ok(Some(AudienceOf {
        list,
        filters: narrows.filters,
        only: by_hand.only,
        leave_out: by_hand.leave_out,
        number: row.number.clone(),
        template: template.map(|(name, language)| TemplateOf { name, language }),
        values: read(&row.values),
        highest_price: row.highest_price.map(|price| price as f64 / 10_000.0),
        search: None,
        everybody: false,
        all_keys: false,
        from: 0,
        count: 0,
        leave_out_campaign: chosen_by_meta::after(row),
    }))
}

impl Asked {
    /// Writes who it is for into its row. `list` is what the list is called.
    pub(super) fn keep(self, list: Option<String>, row: &mut WhatsAppCampaign) {
        row.list_id = list.is_some().then_some(self.list);
        row.list = list;
        row.filters = object(&Narrows {
            filters: self.filters,
        });
        row.by_hand = object(&ByHand {
            only: self.only,
            leave_out: self.leave_out,
        });
        row.values = object(&self.values);
        row.number = self.number.name;
    }

    /// Who the campaign of a row is for, with the row of its template.
    pub(super) async fn of_row(
        db: &Database,
        row: &WhatsAppCampaign,
    ) -> anyhow::Result<Result<(Asked, WhatsAppTemplate), Gone>> {
        let by = WhatsAppBy::Person;
        let saved = saved(db, row).await?;
        let Some(saved) = saved.filter(|saved| !saved.list.is_empty()) else {
            return Ok(Err(Gone::List));
        };
        let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&row.number]);
        let Some(number) = number.await? else {
            return Ok(Err(Gone::Number));
        };
        let key = [&row.template, &row.language].map(|part| part.as_deref().unwrap_or_default());
        let Some(template) = db.whatsapp_row::<WhatsAppTemplate>(by, &key).await? else {
            return Ok(Err(Gone::Template));
        };
        let asked = Asked {
            list: saved.list,
            filters: saved.filters,
            only: saved.only,
            leave_out: saved.leave_out,
            number,
            template: Some(templates::template(&template)),
            values: saved.values,
            highest_price: saved.highest_price,
            after: Vec::from_iter(saved.leave_out_campaign),
        };
        Ok(Ok((asked, template)))
    }

    /// What everybody's message says the same.
    pub(super) fn texts(&self) -> BTreeMap<String, String> {
        let text = |(key, from): (&String, &ValueFrom)| match from {
            ValueFrom::Text(text) => Some((key.clone(), text.clone())),
            ValueFrom::Column(_) => None,
        };
        self.values.iter().filter_map(text).collect()
    }

    /// The column that each other value comes from: first of those that are written as the list
    /// shows them, then of amounts and quantities, which count as they are in the list.
    pub(super) fn columns(&self) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        let counted = self.template.iter().flat_map(slots);
        let counted = counted.filter(|slot| matches!(slot.takes, Takes::Amount | Takes::Quantity));
        let counted: BTreeSet<String> = counted.map(|slot| slot.key).collect();
        let column = |(key, from): (&String, &ValueFrom)| match from {
            ValueFrom::Column(column) => Some((key.clone(), column.clone())),
            ValueFrom::Text(_) => None,
        };
        let columns = self.values.iter().filter_map(column);
        columns.partition(|(key, _)| !counted.contains(key))
    }
}

/// A price in the whole unit of a currency as the row keeps it, in ten-thousandths.
pub(super) fn price(price: f64) -> i64 {
    (price * 10_000.0).round() as i64
}
