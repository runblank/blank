//! Everything that a campaign names, looked up, and who would get it.

use blank_db::{WhatsAppAudiencePage, WhatsAppBy, WhatsAppNumber, WhatsAppTemplate};
use blank_whatsapp::{
    Money, Refusal, SaveCampaign,
    refusals::campaigns::nobody_matches,
    rules::campaigns::{Known, has_link},
    stops,
};

use super::{
    audience::{Asked, Reach},
    chosen_by_meta, columns, values,
};
use crate::whatsapp::{
    functions::{By, Work, broke},
    send::{Stands, find_template, which_number},
};

/// Everything a campaign names, found.
pub(super) struct Looked {
    /// What the list is called. Missing while nobody is chosen.
    pub(super) list: Option<String>,
    pub(super) template: Option<WhatsAppTemplate>,
    pub(super) asked: Asked,
    /// Who would get it, as soon as it has a list.
    pub(super) reach: Option<Reach>,
}

/// Whether a person can put the draft away like this and see to it later. This is looked at
/// again when the campaign starts.
pub(super) fn can_wait(work: &Work, wrong: &Refusal) -> bool {
    let at = wrong.at.as_deref().unwrap_or_default();
    let later = match at {
        "name" | "from" => false,
        "audience" | "meta_chooses.ends" => true,
        at => wrong.empty || at.starts_with("values."),
    };
    work.by == By::Hand && later
}

/// Looks up what a campaign names and who would get it. Notes what is wrong, and gives nothing
/// when it names something that isn't there.
pub(super) async fn look_at(
    work: &Work,
    stands: &Stands,
    with: &mut SaveCampaign,
    known: &mut Known,
    found: &mut Vec<Refusal>,
) -> Result<Option<Looked>, Vec<Refusal>> {
    let template = match with.template.trim() {
        "" => None,
        name => match find_template(work, (name, with.language.as_deref())).await {
            Ok(template) => Some(template),
            Err(wrong) => {
                found.extend(wrong);
                None
            }
        },
    };
    let number = number(work, &with.from, found).await?;
    let lists = work.db.whatsapp_list_columns().await.map_err(broke)?;
    let list = match columns::list(&lists, &with.audience.list) {
        Ok(list) => Some(list),
        // An empty field is said to be empty, as long as there is something to choose.
        Err(wrong) => {
            let chosen = !with.audience.list.is_empty();
            let nothing_to_choose = lists.is_empty() && work.by != By::Hand;
            found.extend((chosen || nothing_to_choose).then_some(wrong));
            None
        }
    };
    let Some(number) = number.filter(|_| !stops(found)) else {
        return Ok(None);
    };
    let narrowed = list.map(|list| columns::filters(list, &with.audience));
    let (filters, wrong) = narrowed.unwrap_or_default();
    found.extend(wrong);
    let (row, template) = template.unzip();
    if let (Some(row), Some(template)) = (&row, &template) {
        known.has_link = has_link(template);
        known.highest_price = template.highest_price.as_ref().map(|highest| Money {
            amount: highest.price,
            currency: stands.currency().to_string(),
        });
        let troubles = stands.of_template(row).into_iter();
        found.extend(troubles.map(|(_, why)| why.warning()));
    }
    if let (Some(list), Some(template)) = (list, &template) {
        found.extend(columns::values(list, template, &mut with.values));
    }
    if stops(found) {
        return Ok(None);
    }
    let chooses = with.meta_chooses.as_ref();
    let mut asked = Asked {
        list: list.map(|list| list.id.clone()).unwrap_or_default(),
        filters,
        only: with.audience.only.clone(),
        leave_out: with.audience.leave_out.clone(),
        number,
        template,
        values: with.values.clone(),
        highest_price: with.highest_price,
        after: Vec::from_iter(chooses.and_then(|chooses| chooses.leave_out_campaign.clone())),
    };
    let page = WhatsAppAudiencePage::default();
    let mut reach = None;
    if let Some(list) = list {
        let reached = asked.reach(&work.shared, &work.db, page).await;
        let Some(reached) = reached.map_err(broke)? else {
            return Ok(None);
        };
        let nobody = &reached.found.nobody;
        let wrong = (!nobody.is_empty()).then(|| nobody_matches(&list.name, nobody));
        found.extend(wrong.filter(|wrong| !can_wait(work, wrong)));
        // Their number stays left out, also when somebody writes their name differently later.
        for number in &reached.found.gone {
            let number = number.as_str().into();
            if !asked.leave_out.contains(&number) {
                asked.leave_out.push(number);
            }
        }
        known.people = reached.found.people;
        let first = list.columns.iter().take(1);
        known.name_columns = first.map(|(name, _)| name.clone()).collect();
        reach = Some(reached);
    }
    let last = reach.as_ref().map(|reach| reach.last_day(stands.now));
    let (_, mut wrong) = values::check(work, stands, &asked, last.unwrap_or(stands.now)).await?;
    if with.meta_chooses.is_some()
        && let Some(template) = &asked.template
    {
        chosen_by_meta::without_products(&template.kind, &mut wrong);
    }
    found.extend(wrong.into_iter().filter(|wrong| !can_wait(work, wrong)));
    Ok(Some(Looked {
        list: list.map(|list| list.name.clone()),
        template: row,
        asked,
        reach,
    }))
}

/// The number it goes out from.
async fn number(
    work: &Work,
    named: &str,
    found: &mut Vec<Refusal>,
) -> Result<Option<WhatsAppNumber>, Vec<Refusal>> {
    let numbers = work.db.whatsapp_numbers(WhatsAppBy::Person).await;
    let numbers = numbers.map_err(broke)?;
    let number = numbers.iter().find(|number| number.name == named).cloned();
    if number.is_none() && !named.is_empty() {
        found.push(which_number(&numbers));
    }
    Ok(number)
}
