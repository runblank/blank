//! Who gets a campaign, who is left out, what it costs about and how many days it takes.

use std::collections::BTreeMap;

use blank_core::{Filter, Json};
use blank_db::{
    Database, WhatsAppAudienceOf, WhatsAppAudiencePage, WhatsAppBy, WhatsAppHome, WhatsAppNumber,
    WhatsAppTemplate,
};
use blank_protocol::{
    Failure, code,
    whatsapp::{Audience, AudienceList, AudienceOf, AudiencePerson, LeftOut, LeftOutWhy, Listed},
};
use blank_whatsapp::{
    Category, Charge, Money, Template, ValueFrom,
    rules::{
        address::{NOT_IN_THE_US, country_of},
        reach,
        values::slots,
    },
};
use serde_json::Value;

use crate::{
    shared::Shared,
    whatsapp::{
        prices::{PriceList, country},
        reading::failed,
    },
};

/// What decides who gets a campaign and what it costs.
pub(super) struct Asked {
    /// The list's id.
    pub(super) list: String,
    pub(super) filters: Vec<Filter>,
    pub(super) only: Vec<Json>,
    pub(super) leave_out: Vec<Json>,
    pub(super) number: WhatsAppNumber,
    pub(super) template: Option<Template>,
    pub(super) values: BTreeMap<String, ValueFrom>,
    pub(super) highest_price: Option<f64>,
    /// The campaigns whose people don't get this one.
    pub(super) after: Vec<String>,
}

/// What came out, with the rows that were asked for.
pub(super) struct Reach {
    pub(super) found: blank_db::WhatsAppAudience,
    pub(super) left_out: Vec<LeftOut>,
    pub(super) days: Vec<u64>,
    pub(super) cost: Option<Money>,
    pub(super) at_most: bool,
}

impl Reach {
    /// The moment the last of them gets it, when it goes out at this one.
    pub(super) fn last_day(&self, at: i64) -> i64 {
        at + 86_400 * self.days.len().saturating_sub(1) as i64
    }

    /// How many get it on each day, also when it's all on the first.
    pub(super) fn each_day(&self) -> Vec<u64> {
        match self.days.is_empty() {
            true => vec![self.found.people],
            false => self.days.clone(),
        }
    }
}

impl Asked {
    pub(super) fn is_offer(&self) -> bool {
        let template = self.template.as_ref();
        template.is_some_and(|template| template.category == Category::Marketing)
    }

    /// The same for the database.
    pub(super) fn of(&self) -> WhatsAppAudienceOf {
        let home = country_of(&self.number.phone).map(|(code, least, most)| WhatsAppHome {
            code: code.to_string(),
            least: least as i32,
            most: most as i32,
        });
        let needed = self.template.iter().flat_map(slots);
        let needed = needed.filter(|slot| !slot.optional);
        WhatsAppAudienceOf {
            list: self.list.clone(),
            filters: self.filters.clone(),
            only: self.only.clone(),
            leave_out: self.leave_out.clone(),
            number: self.number.name.clone(),
            home,
            offer: self
                .is_offer()
                .then(|| NOT_IN_THE_US.map(i32::from).to_vec()),
            needs: needed
                .filter_map(|slot| match self.values.get(&slot.key)? {
                    ValueFrom::Column(column) => Some(column.clone()),
                    ValueFrom::Text(_) => None,
                })
                .collect(),
            exact: self.columns().1.into_values().collect(),
            after: self.after.clone(),
        }
    }

    /// Works it out as the person. Nothing when there is no such list for them.
    pub(super) async fn reach(
        &self,
        shared: &Shared,
        db: &Database,
        page: WhatsAppAudiencePage,
    ) -> anyhow::Result<Option<Reach>> {
        let Some(found) = db.whatsapp_audience(self.of(), page).await? else {
            return Ok(None);
        };
        // Everybody's messages of today are Blank's own to know.
        let own = shared.database();
        let own = own.as_ref().unwrap_or(db);
        let days = match self.number.people_a_day.map(u64::try_from) {
            Some(Ok(most)) => {
                let today = own.whatsapp_written_first("").await?.people;
                let left = most.saturating_sub(today.into());
                reach::days(found.people - found.first, found.first, left, most)
            }
            _ => Vec::new(),
        };
        let prices = PriceList::now(shared, db).await?;
        let (cost, at_most) = self.cost(&found.charged, prices.as_ref()).unzip();
        Ok(Some(Reach {
            left_out: left_out(&found.left_out),
            days,
            cost,
            at_most: at_most.unwrap_or_default(),
            found,
        }))
    }

    /// What it costs for these people, counted by the first digits of their phone numbers, and
    /// whether that is the most it can be.
    pub(super) fn cost(
        &self,
        people: &[(String, u64)],
        prices: Option<&PriceList>,
    ) -> Option<(Money, bool)> {
        let (template, prices) = (self.template.as_ref()?, prices?);
        let currency = &prices.currency;
        let own = self
            .highest_price
            .and_then(|price| Money::of(price, currency));
        let set = template.highest_price.as_ref().filter(|set| set.price > 0);
        let highest = own.map(|price| price.amount).or(set.map(|set| set.price));
        let highest = highest.filter(|price| self.is_offer() && *price > 0);
        if let Some(price) = highest {
            // The prices of single countries move with the one of the campaign.
            let each = |who: &str| match set {
                Some(set) => {
                    let there = set.in_country(country(who).unwrap_or_default());
                    price.saturating_mul(there) / set.price
                }
                None => price,
            };
            let most = people.iter().map(|(who, count)| {
                let count = i64::try_from(*count).unwrap_or(i64::MAX);
                each(who).saturating_mul(count)
            });
            let most = Money {
                amount: most.fold(0, i64::saturating_add),
                currency: currency.to_string(),
            };
            return Some((most, true));
        }
        let cost = prices.sum(Charge::Template(template.category), people)?;
        Some((cost, false))
    }
}

fn why(word: &str) -> Option<LeftOutWhy> {
    serde_json::from_value(Value::String(word.to_string())).ok()
}

fn left_out(counted: &[(String, u64)]) -> Vec<LeftOut> {
    let one = |(word, count): &(String, u64)| {
        let (why, count) = (why(word)?, *count);
        Some(LeftOut { why, count })
    };
    counted.iter().filter_map(one).collect()
}

/// The owner's lists with phone numbers.
pub(in crate::whatsapp) async fn lists(db: &Database) -> Result<Vec<AudienceList>, Failure> {
    let lists = db.whatsapp_phone_lists().await.map_err(failed)?;
    let lists = lists.into_iter().map(|list| AudienceList {
        list: list.id,
        name: list.name,
        phone: list.phone,
        people: list.people,
    });
    Ok(lists.collect())
}

/// Who would get a campaign that somebody is writing.
pub(in crate::whatsapp) async fn audience(
    shared: &Shared,
    db: &Database,
    asked: AudienceOf,
) -> Result<Audience, Failure> {
    let by = WhatsAppBy::Person;
    let gone = |what: &str| Failure::new(code::FAILED, format!("There is no such {what}."));
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&asked.number]);
    let number = number.await.map_err(failed)?;
    let template = match &asked.template {
        Some(of) => {
            let row = db.whatsapp_row::<WhatsAppTemplate>(by, &[&of.name, &of.language]);
            let row = row.await.map_err(failed)?;
            let row = row.ok_or_else(|| gone("template"))?;
            Some(crate::whatsapp::templates::template(&row))
        }
        None => None,
    };
    let page = WhatsAppAudiencePage {
        search: asked.search,
        everybody: asked.everybody,
        keys: asked.all_keys,
        from: asked.from,
        count: asked.count,
    };
    let from = page.from;
    let asked = Asked {
        list: asked.list,
        filters: asked.filters,
        only: asked.only,
        leave_out: asked.leave_out,
        number: number.ok_or_else(|| gone("number"))?,
        template,
        values: asked.values,
        highest_price: asked.highest_price,
        after: asked.leave_out_campaign.into_iter().collect(),
    };
    let reach = asked.reach(shared, db, page).await.map_err(failed)?;
    let reach = reach.ok_or_else(|| gone("list"))?;
    let rows = reach.found.rows.into_iter().map(|row| AudiencePerson {
        key: row.key,
        person: row.person,
        phone: row.phone,
        values: row.values,
        left_out: row.left_out.as_deref().and_then(why),
        unticked: row.unticked,
    });
    Ok(Audience {
        gets_it: reach.found.people,
        people: Listed {
            rows: rows.collect(),
            from,
            total: reach.found.found,
            all: reach.found.all,
        },
        all_keys: reach.found.keys,
        left_out: reach.left_out,
        days: reach.days,
        cost: reach.cost,
        at_most: reach.at_most,
    })
}
