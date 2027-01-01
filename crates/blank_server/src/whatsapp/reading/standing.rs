//! How WhatsApp stands for one person: the numbers, and what has to be known or fixed.

use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppNumber};
use blank_protocol::{
    Failure,
    whatsapp::{Number, NumberState, Problem, Standing},
};

use super::failed;
use crate::shared::{Shared, unix_secs};

pub(in crate::whatsapp) async fn standing(
    shared: &Shared,
    db: &Database,
) -> Result<Standing, Failure> {
    let by = WhatsAppBy::Person;
    let numbers = db.whatsapp_numbers(by).await.map_err(failed)?;
    if numbers.is_empty() {
        return Ok(Standing::default());
    }
    let account = db.whatsapp_account(by).await.map_err(failed)?;
    let mut problems = Vec::new();
    let copied = account
        .as_ref()
        .and_then(|account| account.templates_copied_at);
    if let Some(since) = shared.whatsapp.meta.out_since(copied) {
        problems.push(Problem::NotReached { since });
    }
    if let Some(account) = &account {
        of_account(account, &mut problems);
    }
    for number in &numbers {
        of_number(number, &mut problems);
    }
    Ok(Standing {
        problems,
        templates_coming: account
            .and_then(|account| account.templates_copying)
            .and_then(|count| count.try_into().ok()),
        numbers: numbers.into_iter().map(shown).collect(),
        ..Standing::default()
    })
}

fn shown(number: WhatsAppNumber) -> Number {
    Number {
        state: match number.state.as_str() {
            "disconnected" => NumberState::Disconnected,
            "stopped" => NumberState::Stopped,
            "locked" => NumberState::Locked,
            _ => NumberState::Working,
        },
        name: number.name,
        phone: number.phone,
        on_phone: number.on_phone,
        can_call: number.can_call,
        blue_tick: number.blue_tick,
        username: number.username,
        people_a_day: number.people_a_day.and_then(|most| most.try_into().ok()),
        people_left_today: number
            .people_left_today
            .and_then(|left| left.try_into().ok()),
        history_percent: number.history_percent.and_then(|part| part.try_into().ok()),
    }
}

/// A moment that is still to come.
fn ahead(until: Option<i64>) -> Option<i64> {
    until.filter(|until| *until > unix_secs() as i64)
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
    let used_up = account.money_left.is_some_and(|left| left <= 0);
    if account.pays_by.as_deref() == Some("money added") && used_up {
        problems.push(Problem::MoneyUsedUp);
    }
    if account.verified_at.is_none() {
        problems.push(Problem::NotVerified);
    }
}

fn of_number(number: &WhatsAppNumber, problems: &mut Vec<Problem>) {
    let name = || number.name.clone();
    if number.state == "disconnected" {
        problems.push(Problem::Disconnected {
            number: name(),
            at: number.state_at,
            phone_unused: number.on_phone,
        });
    }
    if let Some(until) = ahead(number.calls_stopped_until) {
        problems.push(Problem::CallsStopped {
            number: name(),
            until,
        });
    }
    if number.quality.as_deref() == Some("Low") {
        problems.push(Problem::LowQuality { number: name() });
    }
}
