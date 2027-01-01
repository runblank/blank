//! How WhatsApp stands for one person: the numbers, the counts, who is calling, and what has
//! to be known or fixed.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppAccount, WhatsAppBy, WhatsAppCall, WhatsAppCalls, WhatsAppCounts,
    WhatsAppFind, WhatsAppNumber, WhatsAppWith,
};
use blank_protocol::{
    Failure,
    whatsapp::{Counts, MOST_ROWS, Problem, Ringing, Standing},
};
use blank_whatsapp::{Clock, WhyLeft};

use super::{ahead, failed, numbers, whole};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::account::paying,
};

pub(in crate::whatsapp) async fn standing(
    shared: &Arc<Shared>,
    db: &Database,
) -> Result<Standing, Failure> {
    let by = WhatsAppBy::Person;
    let seen = db.whatsapp_numbers(by).await.map_err(failed)?;
    if seen.is_empty() {
        return Ok(Standing::default());
    }
    let account = db.whatsapp_account(by).await.map_err(failed)?;
    let all = WhatsAppFind {
        count: MOST_ROWS,
        ..WhatsAppFind::default()
    };
    let ringing = db.whatsapp_list::<WhatsAppWith<WhatsAppCall>>(WhatsAppCalls::Ringing, all);
    let ringing = ringing.await.map_err(failed)?;
    let counted = db.whatsapp_counts().await.map_err(failed)?;
    let catalog = account
        .as_ref()
        .is_some_and(|account| account.catalog.is_some());
    let mut problems = Vec::new();
    let copied = account
        .as_ref()
        .and_then(|account| account.templates_copied_at);
    if let Some(since) = shared.whatsapp.meta.out_since(copied) {
        problems.push(Problem::NotReached { since });
    }
    if let Some(account) = &account {
        of_account(account, &mut problems);
        let (clock, now) = (Clock::of(Some(db.time_zone())), unix_secs() as i64);
        let unpaid = paying::problems(account, &clock, now);
        if !unpaid.is_empty() {
            paying::watch(shared);
        }
        problems.extend(unpaid);
        if account.verified_at.is_none() {
            problems.push(Problem::NotVerified);
        }
    }
    for number in &seen {
        of_number(number, &mut problems);
    }
    Ok(Standing {
        problems,
        review_asked_at: account.as_ref().and_then(|account| account.review_asked_at),
        templates_coming: account
            .and_then(|account| account.templates_copying)
            .and_then(|count| count.try_into().ok()),
        counts: counts(&counted, catalog),
        ringing: ringing.rows.into_iter().rev().map(rings).collect(),
        numbers: seen.into_iter().map(numbers::number).collect(),
    })
}

fn rings(found: WhatsAppWith<WhatsAppCall>) -> Ringing {
    Ringing {
        call: found.row.id,
        chat: found.row.chat,
        person: found.person,
        phone: found.phone,
        number: found.row.number,
        since: found.row.started_at,
    }
}

/// The products only count once a catalog is set up.
fn counts(counted: &WhatsAppCounts, catalog: bool) -> Counts {
    Counts {
        not_answered: whole(counted.not_answered),
        missed: whole(counted.missed),
        templates: whole(counted.templates),
        flows: whole(counted.flows),
        campaigns: whole(counted.campaigns),
        scheduled: whole(counted.scheduled),
        drafts: whole(counted.drafts),
        links: whole(counted.links),
        ad_greetings: whole(counted.ad_greetings),
        signup_links: whole(counted.signup_links),
        signup_links_on: whole(counted.signup_links_on),
        products: catalog.then(|| whole(counted.products)),
    }
}

fn of_account(account: &WhatsAppAccount, problems: &mut Vec<Problem>) {
    if let Some(at) = account.locked_at {
        problems.push(Problem::Locked { at });
    }
    if let Some(until) = ahead(account.stopped_until) {
        problems.push(Problem::MessagesStopped { until });
    }
    if let Some(until) = ahead(account.templates_stopped_until) {
        problems.push(Problem::TemplatesStopped { until });
    }
}

fn of_number(number: &WhatsAppNumber, problems: &mut Vec<Problem>) {
    let name = || number.name.clone();
    if number.state == "disconnected" {
        let why = WhyLeft::of(number.stopped_why.as_deref());
        problems.push(Problem::Disconnected {
            number: name(),
            at: number.state_at,
            phone_unused: why == WhyLeft::PhoneUnused,
            on_its_phone: why == WhyLeft::OnItsPhone,
        });
    }
    if let Some(until) = ahead(number.calls_stopped_until) {
        problems.push(Problem::CallsStopped {
            number: name(),
            until,
        });
    }
    if let Some(until) = ahead(number.calls_in_stopped_until) {
        problems.push(Problem::CallsInStopped {
            number: name(),
            until,
        });
    }
    if number.profile.contains_key("name_in_review") {
        problems.push(Problem::NameInReview { number: name() });
    }
    if number.quality.as_deref() == Some("Low") {
        problems.push(Problem::LowQuality { number: name() });
    }
}
