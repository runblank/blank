//! Everything that a campaign names, looked up, and who would get it.

use blank_db::{WhatsAppAudiencePage, WhatsAppBy, WhatsAppNumber, WhatsAppTemplate};
use blank_whatsapp::{
    Money, Refusal, SaveCampaign,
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
    /// What the list is called.
    pub(super) list: String,
    pub(super) template: WhatsAppTemplate,
    pub(super) asked: Asked,
    pub(super) reach: Reach,
}

/// Looks up what a campaign names and who would get it. Notes what is wrong, and gives nothing
/// when something is missing.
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
        Ok(list) => list,
        Err(wrong) => {
            // An empty field is said to be empty, as long as there is something to choose.
            let chosen = !with.audience.list.is_empty() || lists.is_empty();
            found.extend(chosen.then_some(wrong));
            return Ok(None);
        }
    };
    let (filters, wrong) = columns::filters(list, &with.audience);
    found.extend(wrong);
    let (Some((row, template)), Some(number)) = (template, number) else {
        return Ok(None);
    };
    known.has_link = has_link(&template);
    known.highest_price = template.highest_price.as_ref().map(|highest| Money {
        amount: highest.price,
        currency: stands.currency().to_string(),
    });
    let troubles = stands.of_template(&row).into_iter();
    found.extend(troubles.map(|(_, why)| why.warning()));
    let wrong = columns::values(list, &template, &mut with.values);
    if stops_here(found, wrong) {
        return Ok(None);
    }
    let chooses = with.meta_chooses.as_ref();
    let asked = Asked {
        list: list.id.clone(),
        filters,
        only: with.audience.only.clone(),
        leave_out: with.audience.leave_out.clone(),
        number,
        template: Some(template),
        values: with.values.clone(),
        highest_price: with.highest_price,
        after: Vec::from_iter(chooses.and_then(|chooses| chooses.leave_out_campaign.clone())),
    };
    let page = WhatsAppAudiencePage::default();
    let reach = asked.reach(&work.shared, &work.db, page).await;
    let Some(reach) = reach.map_err(broke)? else {
        return Ok(None);
    };
    known.people = reach.found.people;
    let first = list.columns.iter().take(1);
    known.name_columns = first.map(|(name, _)| name.clone()).collect();
    let (_, mut wrong) = values::check(work, stands, &asked, reach.last_day(stands.now)).await?;
    if with.meta_chooses.is_some()
        && let Some(template) = &asked.template
    {
        chosen_by_meta::without_products(&template.kind, &mut wrong);
    }
    // A person can put a draft away before all of it is filled in.
    let later = |wrong: &Refusal| work.by == By::Hand && wrong.empty;
    found.extend(wrong.into_iter().filter(|wrong| !later(wrong)));
    Ok(Some(Looked {
        list: list.name.clone(),
        template: row,
        asked,
        reach,
    }))
}

/// Notes what is wrong, and says whether anything found until now stops the campaign.
fn stops_here(found: &mut Vec<Refusal>, wrong: Vec<Refusal>) -> bool {
    found.extend(wrong);
    stops(found)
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
