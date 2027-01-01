//! Submitting a template to Meta's review: a draft for the first time, or the edit of one that
//! Meta has.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Category, Refusal, SubmitTemplate, TemplateState,
    refusals::{business::no_price_agreement, templates::all_used, to_fix},
};
use serde_json::{Value, json};

use super::{
    asked::Asked,
    copy,
    given::as_given,
    meta_groups, named,
    now::{Now, name_in_use},
    offer::{OfferSetting, set_offer},
    row, stands,
};
use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    may,
    meta::MetaError,
    news, offers,
};

/// Meta's subcodes for a template it can't take in: there is no room, or the name is in use.
const NO_ROOM: i64 = 2_388_019;
pub(super) const NAME_IN_USE: i64 = 2_388_024;

pub(in crate::whatsapp) async fn submit_template(
    work: &Work,
    with: SubmitTemplate,
    step: Step,
) -> Answer<SubmitTemplate> {
    let before = named(work, &with.name, Some(&with.language))
        .await?
        .remove(0);
    let (edit, state) = (row::edit(&before), row::state(&before));
    let has_it = matches!(
        state,
        TemplateState::InReview | TemplateState::Active | TemplateState::Paused
    );
    if edit.is_none() && has_it {
        let stands = stands(&before);
        return Ok(match step {
            Step::Check => (Came::Would(json!(stands)), Vec::new()),
            Step::Do => (Came::Done(stands), Vec::new()),
        });
    }
    let template = edit.unwrap_or_else(|| row::template(&before));
    let new = before.meta_id.is_none();
    let mut now = Now::of(work).await?;
    let account = now.account.as_ref();
    let usual = account.map(offers::usual).unwrap_or_default();
    let mine = (!new).then(|| row::template(&before));
    let setting = OfferSetting::between(mine.as_ref(), &template, usual);
    let no_agreement = setting.has_price() && !account.is_some_and(offers::takes_prices);
    let no_agreement = no_agreement.then(no_price_agreement);
    if has_it && mine.is_some_and(|mine| setting.is_all(&mine, &template)) {
        let warned = nothing_stops(now.stopped().into_iter().chain(no_agreement).collect())?;
        if step == Step::Check {
            return Ok((Came::Would(json!(stands(&before))), warned));
        }
        let row = set_offer(work, &before, &setting).await?;
        return Ok((Came::Done(stands(&row)), warned));
    }
    let mut checked = now.check(work, &template, false, !new).await?;
    if matches!(work.by, By::Agent { .. }) {
        checked.iter_mut().for_each(as_given);
    }
    let mut found = now.stopped();
    found.extend(now.not_editable(&before));
    found.extend(now.no_room().filter(|_| new));
    found.extend(no_agreement);
    let mistakes = checked.iter().filter(|no| !no.warns).count();
    if mistakes > 0 {
        found.push(to_fix(mistakes, "save_template"));
    }
    found.extend(checked);
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let mut will_be = stands(&before);
        will_be.state = TemplateState::InReview.name().to_string();
        return Ok((Came::Would(json!(will_be)), warned));
    }

    // It is written first, so that Postgres says no before Meta hears of it, and tried before
    // its files go there.
    let at = now.at;
    let key = [before.name.as_str(), before.language.as_str()];
    let new_one = template.clone();
    let begin = move |row: &mut WhatsAppTemplate| {
        if state == TemplateState::Active {
            row::count_edit(row, at);
        }
        row::stands(row, TemplateState::InReview, at);
        row::write(row, &new_one);
        row.edit = None;
        row.edited_at = at;
    };
    may::change(&work.db, &key, begin.clone()).await?;
    let asked = Asked::prepare(work, &now, &before, &template, &setting).await?;
    let begun = work.db.change_whatsapp_row(WhatsAppBy::Person, &key, begin);
    let begun = begun.await.map_err(broke)?.ok_or_else(not_allowed)?;
    news::changed(&work.shared, &[Part::Templates], None);

    let change: Change = match asked.ask(work).await {
        Ok(said) => Box::new(move |row| answered(row, &said, at)),
        // Meta may have it all the same. The list of its templates will say so.
        Err(MetaError::NoAnswer) if new => {
            copy::connected(&work.shared);
            return Ok((Came::Done(stands(&begun)), warned));
        }
        Err(no) => {
            let (why, before) = (refusal(&no, &now, &before), before.clone());
            keep(work, &key, Box::new(move |row| put_back(row, before, at))).await?;
            if !matches!(no, MetaError::NoKey | MetaError::NotReached) {
                copy::connected(&work.shared);
            }
            return Err(vec![why]);
        }
    };
    let row = keep(work, &key, change).await?.unwrap_or(begun);
    if let (true, Some(_), Some(group)) = (new, &row.meta_id, &row.group_name) {
        let (shared, db, group) = (work.shared.clone(), work.db.clone(), group.clone());
        tokio::spawn(async move { meta_groups::joined(&shared, &db, &group).await });
    }
    Ok((Came::Done(stands(&row)), warned))
}

type Change = Box<dyn FnOnce(&mut WhatsAppTemplate) + Send>;

/// Writes down what Meta said.
async fn keep(
    work: &Work,
    key: &[&str],
    change: Change,
) -> Result<Option<WhatsAppTemplate>, Vec<Refusal>> {
    let changed = work.db.change_whatsapp_row(WhatsAppBy::Blank, key, change);
    let row = changed.await.map_err(broke)?;
    news::changed(&work.shared, &[Part::Templates], None);
    Ok(row)
}

/// Whether nothing was heard of the template since it was submitted at this moment.
fn still_waits(row: &WhatsAppTemplate, at: i64) -> bool {
    row::state(row) == TemplateState::InReview && row.state_at == at
}

/// Takes over what Meta answered. What it told meanwhile is newer.
fn answered(row: &mut WhatsAppTemplate, said: &Value, at: i64) {
    if let Some(id) = said["id"].as_str() {
        row.meta_id = Some(id.to_string());
    }
    if let Some(category) = said["category"].as_str().and_then(Category::read) {
        row::moved(row, category, at);
    }
    // A list that Meta wrote a moment before doesn't have it yet, and then it is a draft again.
    if still_waits(row, at) || row::state(row) == TemplateState::Draft {
        let state = said["status"].as_str().and_then(TemplateState::read);
        row::stands(row, state.unwrap_or(TemplateState::InReview), at);
    }
}

/// Meta didn't take it, so it is what it was. What Blank counted meanwhile stays.
fn put_back(row: &mut WhatsAppTemplate, before: WhatsAppTemplate, at: i64) {
    if !still_waits(row, at) {
        return;
    }
    let counted = std::mem::replace(row, before);
    row.group_name = counted.group_name;
    row.quality = counted.quality;
    row.used_at = counted.used_at;
    (row.sent, row.delivered) = (counted.sent, counted.delivered);
    (row.read, row.tapped) = (counted.read, counted.tapped);
}

/// Meta's no, in Blank's words where it has some.
fn refusal(no: &MetaError, now: &Now, row: &WhatsAppTemplate) -> Refusal {
    let sub = match no {
        MetaError::No(no) => no.sub,
        _ => None,
    };
    let account = now.account.as_ref();
    let most = account.and_then(|account| account.templates_most);
    match (sub, most) {
        (Some(NO_ROOM), Some(most)) => all_used(most.unsigned_abs().into()),
        (Some(NAME_IN_USE), _) => name_in_use(row),
        _ => no.refusal(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: i64 = 1_798_783_200;

    fn submitted() -> WhatsAppTemplate {
        WhatsAppTemplate {
            category: "Utility".to_string(),
            state: "in review".to_string(),
            state_at: AT,
            ..WhatsAppTemplate::default()
        }
    }

    #[test]
    fn what_meta_told_before_it_answered_stays() {
        let said = json!({ "id": "77", "status": "PENDING", "category": "UTILITY" });
        let mut row = submitted();
        answered(&mut row, &said, AT);
        assert_eq!(
            (row.state.as_str(), row.meta_id.as_deref()),
            ("in review", Some("77"))
        );

        let mut row = submitted();
        row::stands(&mut row, TemplateState::Active, AT + 1);
        answered(&mut row, &said, AT);
        assert_eq!(
            (row.state.as_str(), row.meta_id.as_deref()),
            ("active", Some("77"))
        );

        let mut row = submitted();
        row::stands(&mut row, TemplateState::Draft, AT);
        answered(&mut row, &said, AT);
        assert_eq!(row.state, "in review");
    }

    #[test]
    fn only_what_was_submitted_is_put_back() {
        let before = WhatsAppTemplate {
            state: "rejected".to_string(),
            sent: 3,
            ..submitted()
        };
        let mut row = submitted();
        row.sent = 4;
        put_back(&mut row, before.clone(), AT);
        assert_eq!((row.state.as_str(), row.sent), ("rejected", 4));

        let mut row = submitted();
        row::stands(&mut row, TemplateState::Active, AT + 1);
        put_back(&mut row, before, AT);
        assert_eq!(row.state, "active");
    }
}
