//! What only a person can do, such as signing in or paying, as a row on their Today.

use std::sync::Arc;

use blank_db::{Database, NewProposal, Proposal, ProposalStatus, WhatsAppBy, WhatsAppNumber};
use blank_protocol::Notice;
use blank_whatsapp::{AskPerson, AskedPerson, PersonStep, Refusal, refusals::none_named, rules};
use serde_json::{Value, json};

use super::functions::{Answer, By, Came, Step, Work, broke, nothing_stops};
use crate::shared::Shared;

pub(super) async fn ask_person(work: &Work, with: AskPerson, step: Step) -> Answer<AskPerson> {
    let mut wrong = Vec::new();
    if with.why.trim().is_empty() {
        wrong.push(Refusal::empty("why", rules::EMPTY));
    }
    let of_number = matches!(
        with.step,
        PersonStep::NameNumber
            | PersonStep::MoveNumber
            | PersonStep::ConnectAgain
            | PersonStep::DisconnectNumber
            | PersonStep::ChangePin
    );
    if let Some(name) = with.about.as_deref().filter(|_| of_number) {
        let number = work
            .db
            .whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Person, &[name]);
        if number.await.map_err(broke)?.is_none() {
            wrong.push(none_named("about", "number"));
        }
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }
    // Asking twice for the same makes no second row.
    let waiting = waiting(&work.db).await.map_err(broke)?;
    let same = waiting.iter().find(|(_, asked)| {
        asked["step"] == json!(with.step) && asked["about"].as_str() == with.about.as_deref()
    });
    if let Some((row, _)) = same {
        return Ok((Came::Done(AskedPerson { row: *row }), warned));
    }
    let card = json!({
        "name": with.about.as_deref().unwrap_or("WhatsApp"),
        "plan": with.why.trim(),
        "step": { "step": with.step, "about": with.about },
    });
    let actor = match work.by {
        By::Hand => work.person.login().to_string(),
        By::Agent { .. } => format!("ai:{}", work.shared.agent()),
    };
    let row = NewProposal {
        card: card.to_string(),
        changes: "[]".to_string(),
        held: false,
        time: None,
        file: None,
    };
    let row = work.db.add_proposal(actor, row).await.map_err(broke)?;
    work.shared.tell(Notice::Changed);
    Ok((Came::Done(AskedPerson { row: row.id }), warned))
}

/// What waits on this person's Today for them to do it, each with the id of its row.
async fn waiting(db: &Database) -> anyhow::Result<Vec<(i64, Value)>> {
    let asked = |row: Proposal| {
        let card: Value = serde_json::from_str(&row.card).ok()?;
        let asked = card.get("step").filter(|step| step.is_object())?;
        Some((row.id, asked.clone()))
    };
    let rows = db.proposals().await?;
    Ok(rows
        .into_iter()
        .filter(|row| row.status == ProposalStatus::Waiting)
        .filter_map(asked)
        .collect())
}

/// Takes the rows off Today that asked for what this person has just done. A row that names
/// nothing is about any number.
pub(super) async fn done(shared: &Arc<Shared>, db: &Database, steps: &[PersonStep], about: &str) {
    let taken = async {
        let mut taken = false;
        for (row, asked) in waiting(db).await? {
            let this = steps.iter().any(|step| asked["step"] == json!(step));
            if this && asked["about"].as_str().is_none_or(|name| name == about) {
                db.withdraw_proposal(row, db.person().to_string()).await?;
                taken = true;
            }
        }
        anyhow::Ok(taken)
    };
    match taken.await {
        Ok(false) => {}
        Ok(true) => shared.tell(Notice::Changed),
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "a row on Today could not be taken off");
        }
    }
}
