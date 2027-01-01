//! What a panel says about how its template stands: why it can't be sent or edited now, and
//! that Meta puts it into another category.

use blank_protocol::whatsapp::{EditLock, Moves, TemplateFound, TemplateState};
use blank_whatsapp::{ARCHIVED_FOR, Money};
use gpui::Context;

use super::TemplatePanel;
use crate::whatsapp::parts::{Help, Notice, NoticeSign, SidePanel, When, amount::charged};

const DAY: i64 = 24 * 60 * 60;

/// For how long after a move Meta can be asked for a review of it.
const REVIEW_FOR: i64 = 60 * DAY;

/// What the server writes before Meta's own words about a rejection.
const FROM_META: &str = "Reason from Meta:";

impl TemplatePanel {
    /// Adds what has to be known about the template to its panel.
    pub(super) fn stands(
        &self,
        found: &TemplateFound,
        panel: SidePanel,
        cx: &Context<Self>,
    ) -> SidePanel {
        let clock = |words: String| Notice::new(words).sign(NoticeSign::Clock);
        let moves = moves_now(found);
        let notice = match found.state {
            TemplateState::Rejected => return panel.reason(rejected(found), cx),
            TemplateState::Paused => clock(paused(found)),
            TemplateState::Disabled => Notice::new(disabled(found)),
            TemplateState::Archived => Notice::new(archived(found)),
            _ => match (&found.edit_lock, moves) {
                (Some(lock), _) => clock(locked(lock)),
                (None, Some(moves)) if moves.on > now() => clock(moving(moves)),
                (None, Some(moves)) => Notice::new(moved(moves)),
                (None, None) => return panel,
            },
        };
        let panel = panel.notice(notice);
        match moves {
            Some(_) => panel.first_action(Help::Review.button(&self.frame)),
            None => panel,
        }
    }
}

/// The move to another category that a person can still ask Meta about.
fn moves_now(found: &TemplateFound) -> Option<&Moves> {
    let active = found.state == TemplateState::Active;
    let moves = found.moves.as_ref().filter(|_| active);
    moves.filter(|moves| moves.on + REVIEW_FOR > now())
}

fn now() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

fn rejected(found: &TemplateFound) -> String {
    let at = When::at(found.state_at).full_date();
    let words = format!("Meta rejected this template on {at}.");
    match &found.why {
        Some(why) => {
            let why = why.strip_prefix(FROM_META).unwrap_or(why).trim();
            format!("{words} Reason: {why}")
        }
        None => words,
    }
}

fn paused(found: &TemplateFound) -> String {
    let at = When::at(found.state_at).full_date_and_time();
    let mut words = format!("Meta paused this template on {at}");
    if let Some(why) = &found.why {
        words += &format!(" because {why}");
    }
    words += ".";
    if let Some(again) = found.sendable_again_at {
        let again = When::at(again).full_date_and_time();
        words += &format!(" You can send it again on {again}.");
    }
    words
}

fn disabled(found: &TemplateFound) -> String {
    let at = When::at(found.state_at).full_date();
    format!(
        "Meta disabled this template on {at} after pausing it twice. You can't send, edit or \
         delete it. To use it again, duplicate it and change the message."
    )
}

fn archived(found: &TemplateFound) -> String {
    let at = When::at(found.state_at).full_date();
    let gone = When::at(found.state_at + ARCHIVED_FOR).full_date();
    let what = match &found.why {
        Some(why) => format!("Meta archived this template on {at} because {why}."),
        None => format!("You archived this template on {at}."),
    };
    format!("{what} It will be deleted on {gone} unless you unarchive it.")
}

fn locked(lock: &EditLock) -> String {
    if lock.used_up {
        let again = When::at(lock.until).full_date();
        return format!(
            "Meta allows 10 edits in 30 days, and you've used them all. You can edit this \
             template again on {again}."
        );
    }
    let at = When::at(lock.until - DAY).full_date_and_time();
    let again = When::at(lock.until).full_date_and_time();
    format!(
        "You edited this template on {at}. Meta allows one edit every 24 hours, so you can edit \
         it again on {again}."
    )
}

fn moving(moves: &Moves) -> String {
    let (to, on) = (moves.to.name(), When::at(moves.on).full_date());
    let words =
        format!("Meta will move this template to {to} on {on} because it reads like an offer.");
    match costs(moves) {
        Some((before, after)) => {
            format!("{words} Each message will then cost about {after} instead of {before}.")
        }
        None => words,
    }
}

fn moved(moves: &Moves) -> String {
    let (to, on) = (moves.to.name(), When::at(moves.on).full_date());
    let words = format!("Meta moved this template to {to} on {on}.");
    match costs(moves) {
        Some((before, after)) => {
            format!("{words} Each message now costs about {after} instead of {before}.")
        }
        None => words,
    }
}

/// What one message costs before and after a move.
fn costs(moves: &Moves) -> Option<(String, String)> {
    let (before, after) = moves.price.as_ref()?;
    let words = |money: &Money| charged(money.amount, &money.currency);
    Some((words(before), words(after)))
}
