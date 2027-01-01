//! Changes a campaign that Meta has: what Meta takes in as it runs, and everything else by
//! submitting it once more, as long as nobody got it.

use blank_db::{WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::{LooksFor, MetaChooses, Part};
use blank_whatsapp::{
    Refusal,
    rules::campaigns::{in_the_past, too_short},
};

use super::{
    AtMeta, asked_of,
    change::{change_both, take_back},
    hand_over::{chooses, template_of},
    lists,
    start::start,
    write,
};
use crate::whatsapp::{
    campaigns::{ready::Ready, start::named},
    functions::{By, Step, Work, broke, not_allowed},
    meta::{Meta, MetaError},
    news,
    send::Stands,
};

/// What a campaign is at Meta beside its budget and its time.
#[derive(PartialEq)]
struct Fixed<'a>(
    &'a Option<String>,
    &'a Option<String>,
    &'a str,
    &'a blank_db::StoredObject,
    bool,
);

impl Fixed<'_> {
    fn of<'a>(row: &'a WhatsAppCampaign, asked: &MetaChooses) -> Fixed<'a> {
        let taps = asked.looks_for == LooksFor::MostLinkTaps;
        Fixed(&row.template, &row.language, &row.number, &row.values, taps)
    }
}

/// What is wrong with the end of a campaign that began at another moment.
pub(in crate::whatsapp::campaigns) fn wrong_end(
    row: &WhatsAppCampaign,
    ends: Option<i64>,
    now: i64,
) -> Option<Refusal> {
    let starts = asked_of(row)?.starts;
    let over = ends.is_some_and(|ends| ends <= now);
    let past = over.then(|| Refusal {
        at: Some("meta_chooses.ends".to_string()),
        ..in_the_past()
    });
    past.or_else(|| too_short(starts, ends))
}

/// Saves what `change` makes of a campaign that Meta has. Gives whether it is a draft now.
pub(in crate::whatsapp::campaigns) async fn save(
    work: &Work,
    stands: Stands,
    before: WhatsAppCampaign,
    change: impl FnOnce(&mut WhatsAppCampaign) + Send + 'static,
) -> Result<bool, Vec<Refusal>> {
    let lost = || vec![Refusal::new(blank_db::NOT_SAVED)];
    let mut after = before.clone();
    change(&mut after);
    let asked_before = asked_of(&before).ok_or_else(lost)?;
    let Some(mut asked) = asked_of(&after) else {
        // Who gets it is chosen in Blank now.
        draft(work, before, after).await?;
        return Ok(true);
    };
    asked.starts = asked_before.starts;
    asked.spent = asked_before.spent.clone();
    let same = Fixed::of(&before, &asked_before) == Fixed::of(&after, &asked);
    // Whoever said yes to it hasn't seen what an agent makes of it.
    let by_hand = work.by == By::Hand;
    if !by_hand || !same || before.state == "rejected" {
        let at = before.goes_out_at.filter(|at| *at > stands.now);
        let row = draft(work, before, after).await?;
        if by_hand {
            // Meta can't change this, so it looks at it once more as a new one.
            start(work, stands, row, at, Step::Do).await?;
        }
        return Ok(!by_hand);
    }
    let who = |row: &WhatsAppCampaign, asked: &MetaChooses| {
        (
            row.list_id.clone(),
            row.filters.clone(),
            row.by_hand.clone(),
            asked.leave_out.clone(),
        )
    };
    let others = who(&before, &asked_before) != who(&after, &asked);
    let of = |asked| chooses(asked, &Default::default(), "");
    let spec = of(&asked).for_change(&of(&asked_before));
    let name = after.name.clone();
    let change = move |row: &mut WhatsAppCampaign| {
        row.name = after.name;
        (row.list, row.list_id) = (after.list, after.list_id);
        (row.filters, row.by_hand) = (after.filters, after.by_hand);
        row.edited_at = 0;
        let at_meta = AtMeta::of(row);
        write(row, &asked, &at_meta);
    };
    change_both(work, &before, change, spec).await?;
    if others {
        people(work, &stands, &name).await?;
    }
    Ok(false)
}

/// Takes it back from Meta, and writes what it is now as a draft.
async fn draft(
    work: &Work,
    before: WhatsAppCampaign,
    after: WhatsAppCampaign,
) -> Result<WhatsAppCampaign, Vec<Refusal>> {
    let name = before.name.clone();
    take_back(work, before, Step::Do).await?;
    let change = move |row: &mut WhatsAppCampaign| {
        *row = WhatsAppCampaign {
            meta_id: None,
            ..after
        };
    };
    let row = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[&name], change);
    let row = row.await.map_err(broke)?.ok_or_else(not_allowed)?;
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    Ok(row)
}

/// Reads who is in it anew, and hands that to Meta. Who got it stays.
async fn people(work: &Work, stands: &Stands, name: &str) -> Result<(), Vec<Refusal>> {
    let no = |no: MetaError| vec![no.refusal()];
    let row = named(work, name).await?;
    let ready = Ready::look(work, stands, &row).await?;
    let ready = ready.map_err(|gone| vec![gone.why()])?;
    let at_meta = AtMeta::of(&row);
    let chosen = template_of(&row, &ready.template, &at_meta.names).map_err(|no| vec![no])?;
    ready.read_again(work, name).await.map_err(broke)?;
    let (Some(own), Some(account), Some(list)) =
        (work.shared.database(), &stands.account, &at_meta.list)
    else {
        return Err(no(MetaError::NoAnswer));
    };
    let meta = Meta::of(&work.shared, &account.id).map_err(no)?;
    lists::fill(&meta, &own, (name, list), &chosen, true).await?;
    work.shared.whatsapp.at_meta.wake(name);
    Ok(())
}
