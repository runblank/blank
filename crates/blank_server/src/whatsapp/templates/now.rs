//! How things stand when somebody wants to change a template, and what stands in the way.

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppTemplate};
use blank_whatsapp::{
    ARCHIVED_FOR, Clock, NAME_TAKEN_FOR, Refusal, Template, TemplateState, editable_again,
    refusals::{business, templates},
    rules::{
        address::calling_code,
        template::{Known, check, plain_body},
    },
};

use super::row;
use crate::{
    shared::unix_secs,
    whatsapp::functions::{Work, broke},
};

/// The seconds in which Meta allows one edit.
const ONE_EDIT_IN: i64 = 24 * 60 * 60;

pub(super) struct Now {
    pub(super) at: i64,
    pub(super) clock: Clock,
    pub(super) account: Option<WhatsAppAccount>,
    /// How many templates Meta has.
    pub(super) at_meta: i64,
}

/// The calling code for phone numbers that a business writes without one.
pub(in crate::whatsapp) fn country(account: &WhatsAppAccount) -> &'static str {
    let country = account.country.as_deref();
    country.and_then(calling_code).unwrap_or_default()
}

impl Now {
    pub(super) async fn of(work: &Work) -> Result<Now, Vec<Refusal>> {
        // The account is Blank's own to know: whoever writes templates may not see all of it.
        let account = work.db.whatsapp_account(WhatsAppBy::Blank);
        Ok(Now {
            at: unix_secs() as i64,
            clock: Clock::of(Some(work.db.time_zone())),
            account: account.await.map_err(broke)?,
            at_meta: 0,
        })
    }

    /// The calling code for phone numbers written without one.
    pub(super) fn country(&self) -> &'static str {
        self.account.as_ref().map(country).unwrap_or_default()
    }

    /// Everything wrong with a template that goes to Meta under this name. `taken` is whether
    /// another one has the name, and `known` whether Meta has this one already.
    pub(super) async fn check(
        &mut self,
        work: &Work,
        template: &Template,
        taken: bool,
        known: bool,
    ) -> Result<Vec<Refusal>, Vec<Refusal>> {
        let Template { name, language, .. } = template;
        let words = [name, language, &template.body, &template.footer];
        let beside = work.db.whatsapp_beside_template(words.map(String::as_str));
        let beside = beside.await.map_err(broke)?;
        self.at_meta = beside.at_meta;
        let plain = plain_body(&template.body);
        let same = beside
            .alike
            .iter()
            .find(|(_, text)| plain_body(text) == plain);
        let free_at = self.name_free_at(work, name, language).await?;
        let free_at = free_at.filter(|_| !known);
        let free_on = free_at.map(|free| self.clock.date(free));
        let flows = |state| work.db.whatsapp_flows_in(WhatsAppBy::Person, state);
        let stopped = flows("stopped").await.map_err(broke)?;
        let flows = flows("published").await.map_err(broke)?;
        let numbers = work.db.whatsapp_numbers(WhatsAppBy::Blank);
        let most = numbers.await.map_err(broke)?;
        let most = most.iter().find_map(|number| number.people_a_day);
        let few = most.and_then(|most| u32::try_from(most).ok());
        let known = Known {
            name_taken: taken,
            name_free_on: free_on.as_deref(),
            same_message: same.map(|(name, _)| name.as_str()),
            flows: Some(&flows),
            stopped_flows: &stopped,
            country: self.country(),
            no_forms: few.is_some_and(|few| few <= templates::TOO_FEW_FOR_FORMS),
        };
        Ok(check(template, &known))
    }

    /// When Meta gives this name again, while it doesn't because a template was deleted.
    pub(super) async fn name_free_at(
        &self,
        work: &Work,
        name: &str,
        language: &str,
    ) -> Result<Option<i64>, Vec<Refusal>> {
        let deleted = work.db.whatsapp_template_deleted_at(name, language);
        let free_at = deleted.await.map_err(broke)?.map(|at| at + NAME_TAKEN_FOR);
        Ok(free_at.filter(|free| *free > self.at))
    }

    /// What stops everything that needs Meta, or every template.
    pub(super) fn stopped(&self) -> Vec<Refusal> {
        let Some(account) = &self.account else {
            return Vec::new();
        };
        let ahead = |until: Option<i64>| until.filter(|until| *until > self.at);
        if let Some(at) = account.locked_at {
            vec![business::locked(at, &self.clock)]
        } else if let Some(until) = ahead(account.stopped_until) {
            vec![business::stopped(until, &self.clock)]
        } else if let Some(until) = ahead(account.templates_stopped_until) {
            vec![business::templates_stopped(until, &self.clock)]
        } else {
            Vec::new()
        }
    }

    /// Why there is no room for one more template.
    pub(super) fn no_room(&self) -> Option<Refusal> {
        let most = self.account.as_ref()?.templates_most?;
        let full = self.at_meta >= i64::from(most);
        full.then(|| templates::all_used(most.unsigned_abs().into()))
    }

    /// Why a template can't be edited now.
    pub(super) fn not_editable(&self, row: &WhatsAppTemplate) -> Option<Refusal> {
        match row::state(row) {
            TemplateState::Draft | TemplateState::Rejected | TemplateState::Paused => None,
            TemplateState::InReview => Some(name_in_use(row)),
            TemplateState::Active => {
                let until = editable_again(&row.edits, self.at)?;
                let last = row.edits.iter().max().copied().unwrap_or_default();
                Some(match until > last + ONE_EDIT_IN {
                    true => templates::edits_used_up(until, &self.clock),
                    false => templates::edited(last, until, &self.clock),
                })
            }
            TemplateState::Disabled | TemplateState::Archived => self.put_away(row),
        }
    }

    /// Why nothing can be done with a template that is disabled or archived.
    pub(super) fn put_away(&self, row: &WhatsAppTemplate) -> Option<Refusal> {
        let (at, clock) = (row.state_at, &self.clock);
        match row::state(row) {
            TemplateState::Disabled => Some(templates::disabled(at, clock)),
            TemplateState::Archived => {
                let by_meta = row.why.as_deref() == Some(row::NOT_USED);
                Some(templates::archived(at, by_meta, at + ARCHIVED_FOR, clock))
            }
            _ => None,
        }
    }
}

pub(super) fn name_in_use(row: &WhatsAppTemplate) -> Refusal {
    let why = format!("{} already exists in {}.", row.name, row.language);
    Refusal::at("name", why).next("another name")
}
