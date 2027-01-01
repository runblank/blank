//! What Meta tells about a template by itself. It can come late, twice or in the wrong order,
//! and the template stands the same in the end.

use std::sync::Arc;

use blank_db::{Database, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Category, TemplateNews, TemplateSaid, TemplateStands, TemplateState};

use super::{copy, row};
use crate::{
    shared::Shared,
    whatsapp::{campaigns::chosen_by_meta, news},
};

/// How far Meta's clock and this one may be apart, in seconds.
const APART: i64 = 60;

/// Takes in one thing Meta told about a template. An error means that it has to be taken in
/// again later.
pub(in crate::whatsapp) async fn hear(
    shared: &Arc<Shared>,
    told: TemplateNews,
) -> anyhow::Result<()> {
    let Some(db) = shared.database() else {
        anyhow::bail!("the workspace is not open");
    };
    if chosen_by_meta::heard(shared, &db, &told).await? {
        return Ok(());
    }
    if told.said == TemplateSaid::Nothing {
        return Ok(());
    }
    let known = find(&db, &told).await?;
    match (known, told.said) {
        (Some(known), TemplateSaid::Deleted) => {
            let since = was_approved(&known).then_some(told.at);
            db.whatsapp_template_deleted(&known.name, &known.language, since)
                .await?;
        }
        (None, TemplateSaid::Deleted) => return Ok(()),
        // One that isn't here was made somewhere else.
        (None, _) | (_, TemplateSaid::Changed) => {
            copy::one(shared, &db, &told.account, &told.id).await?;
        }
        (Some(known), said) => {
            let (id, at) = (told.id, told.at);
            let key = [known.name.as_str(), known.language.as_str()];
            db.change_whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Blank, &key, move |row| {
                row.meta_id = Some(id);
                take_in(row, at, said);
            })
            .await?;
        }
    }
    news::changed(shared, &[Part::Templates], None);
    Ok(())
}

/// The template that is meant: by Meta's id of it, or by its name while Blank hasn't heard the
/// id. Another one with this name was made after the one Meta speaks of.
async fn find(db: &Database, told: &TemplateNews) -> anyhow::Result<Option<WhatsAppTemplate>> {
    let by = WhatsAppBy::Blank;
    let found = db.whatsapp_row_of_meta::<WhatsAppTemplate>(by, &told.id);
    if let Some(found) = found.await? {
        return Ok(Some(found));
    }
    let named = db.whatsapp_row::<WhatsAppTemplate>(by, &[&told.name, &told.language]);
    let named = named.await?;
    Ok(named.filter(|row| row.meta_id.is_none() && row::state(row) != TemplateState::Draft))
}

/// Whether Meta keeps its name for a while once it is deleted.
pub(super) fn was_approved(row: &WhatsAppTemplate) -> bool {
    match row::state(row) {
        TemplateState::Active
        | TemplateState::Paused
        | TemplateState::Disabled
        | TemplateState::Archived => true,
        TemplateState::InReview | TemplateState::Rejected => row.used_at.is_some(),
        TemplateState::Draft => false,
    }
}

fn take_in(row: &mut WhatsAppTemplate, at: i64, said: TemplateSaid) {
    match said {
        TemplateSaid::Stands(now) => stands(row, now),
        TemplateSaid::Moves { to, on } => {
            let over = row.moved_at.is_some_and(|moved| moved >= on);
            if !over && Category::named(&row.category) != Some(to) {
                row.moves_to = Some(to.name().to_string());
                row.moves_on = Some(on);
            }
        }
        TemplateSaid::Moved { to, .. } => {
            if row.moved_at.is_none_or(|moved| moved <= at) {
                row::moved(row, to, at);
            }
        }
        TemplateSaid::Changed | TemplateSaid::Deleted | TemplateSaid::Nothing => {}
    }
}

fn stands(row: &mut WhatsAppTemplate, now: TemplateStands) {
    let before = row::state(row);
    // The end of a review can carry a moment just before the one it was asked for here.
    let waits = before == TemplateState::InReview;
    let slack = if waits { APART } else { 0 };
    if now.since + slack < row.state_at {
        return;
    }
    // Meta says once more what is known here, such as what somebody did in Blank.
    let again = before == now.state && now.since <= row.state_at + APART;
    match again {
        true => row.state_at = row.state_at.max(now.since),
        false => row::stands(row, now.state, now.since),
    }
    row.why = now.why.or(row.why.take());
    if now.state == TemplateState::Paused {
        row.sendable_again_at = now.until.or(row.sendable_again_at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_798_783_200;

    fn template(state: TemplateState, state_at: i64) -> WhatsAppTemplate {
        WhatsAppTemplate {
            name: "offer".to_string(),
            category: "Utility".to_string(),
            state: state.name().to_string(),
            state_at,
            edited_at: state_at,
            ..WhatsAppTemplate::default()
        }
    }

    fn now(state: TemplateState, since: i64, until: Option<i64>) -> TemplateSaid {
        TemplateSaid::Stands(TemplateStands {
            state,
            why: None,
            since,
            until,
        })
    }

    #[test]
    fn the_last_state_stays_in_any_order() {
        use TemplateState::{Active, InReview, Paused};
        let told = [
            (T + 10, now(Active, T + 10, None)),
            (T + 500, now(Paused, T + 500, Some(T + 11_300))),
            (T + 11_300, now(Active, T + 11_300, None)),
            (T + 20_000, now(Paused, T + 20_000, Some(T + 41_600))),
        ];
        let orders = [[0, 1, 2, 3], [3, 2, 1, 0], [1, 3, 0, 2], [2, 2, 3, 3]];
        for order in orders {
            let mut row = template(InReview, T + 12);
            for place in order {
                let (at, said) = told[place].clone();
                take_in(&mut row, at, said);
            }
            assert_eq!(row.state, "paused");
            assert_eq!(row.sendable_again_at, Some(T + 41_600));
        }
        // Also when everything happens within a minute.
        let mut row = template(Active, T);
        for (state, at) in [(Paused, T + 10), (Paused, T + 12), (Active, T + 11)] {
            take_in(&mut row, at, now(state, at, None));
        }
        assert_eq!(row.state, "paused");
        // An approval from before the last edit doesn't end its review.
        let mut row = template(InReview, T + 1_000);
        take_in(&mut row, T, now(Active, T, None));
        assert_eq!(row.state, "in review");
    }

    #[test]
    fn a_move_is_done_once() {
        let (from, to) = (Category::Utility, Category::Marketing);
        let ahead = || TemplateSaid::Moves { to, on: T + 86_400 };
        let done = || TemplateSaid::Moved { from, to };
        let mut row = template(TemplateState::Active, T);
        take_in(&mut row, T, ahead());
        assert_eq!(row.category, "Utility");
        assert_eq!(row.moves_on, Some(T + 86_400));
        take_in(&mut row, T + 86_405, done());
        let after = row.clone();
        assert_eq!(after.category, "Marketing");
        assert_eq!(after.moved_from.as_deref(), Some("Utility"));
        take_in(&mut row, T, ahead());
        take_in(&mut row, T + 86_405, done());
        assert!(row == after);
    }

    #[test]
    fn meta_archives_what_nobody_used_for_a_year() {
        use TemplateState::{Active, Archived};
        let year = 366 * 24 * 60 * 60;
        let mut row = template(Active, T);
        take_in(&mut row, T + year, now(Archived, T + year, None));
        assert_eq!(row.why.as_deref(), Some(row::NOT_USED));
        let mut row = template(Active, T);
        take_in(&mut row, T + 9, now(Archived, T + 9, None));
        assert_eq!(row.why, None);
    }
}
