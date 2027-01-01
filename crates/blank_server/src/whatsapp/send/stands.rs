//! What stands in the way of writing to somebody, before anything is sent: the number, the
//! account, its money, the template, and the chat itself.

use blank_db::{
    Database, WhatsAppAccount, WhatsAppBy, WhatsAppChat, WhatsAppGroup, WhatsAppNumber,
    WhatsAppTemplate,
};
use blank_whatsapp::{
    ButtonKind, Clock, Content, Refusal,
    refusals::{business, chats, groups, templates},
};

use super::whom::Whom;
use crate::{
    shared::unix_secs,
    whatsapp::{
        account::{self, without_template},
        functions::{Work, broke},
        templates::template,
    },
};

/// From October 13, 2027, Meta sends offers only for businesses that accepted its terms.
const TERMS_NEEDED_FROM: i64 = 1_823_385_600;

pub(super) const ANOTHER: &str = "another active template";

/// How things stand now, for one that is to be sent.
pub(in crate::whatsapp) struct Stands {
    pub(in crate::whatsapp) account: Option<WhatsAppAccount>,
    pub(in crate::whatsapp) clock: Clock,
    pub(in crate::whatsapp) now: i64,
    /// The names of the flows that Meta stopped.
    pub(in crate::whatsapp) stopped_flows: Vec<String>,
}

/// What stops everything a number sends, or everything that goes out with a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::whatsapp) enum Stops {
    Locked,
    /// Meta let nothing through for some days, or nothing that is sent by template.
    Stopped,
    Disconnected,
    NoMoney,
    TemplatePaused,
    TemplateDisabled,
    /// It is no template that can be sent, such as a rejected one.
    TemplateNotActive,
    /// A button of the template opens a flow that Meta stopped.
    FlowStopped,
    NoTerms,
}

impl Stands {
    pub(in crate::whatsapp) async fn read(db: &Database, by: WhatsAppBy) -> anyhow::Result<Stands> {
        Ok(Stands {
            account: db.whatsapp_account(by).await?,
            stopped_flows: db.whatsapp_flows_in(by, "stopped").await?,
            clock: Clock::of(Some(db.time_zone())),
            now: unix_secs() as i64,
        })
    }

    pub(in crate::whatsapp) async fn now(work: &Work) -> Result<Stands, Vec<Refusal>> {
        // The account is Blank's own to know: whoever sends may not see all of it.
        let (db, by) = match work.shared.database() {
            Some(db) => (db, WhatsAppBy::Blank),
            None => (work.db.clone(), WhatsAppBy::Person),
        };
        Stands::read(&db, by).await.map_err(broke)
    }

    /// The currency the account pays in. Empty when it isn't known.
    pub(in crate::whatsapp) fn currency(&self) -> &str {
        let account = self.account.as_ref();
        let currency = account.and_then(|account| account.currency.as_deref());
        currency.unwrap_or_default()
    }

    /// What stops everything that this number sends.
    pub(in crate::whatsapp) fn of_number(&self, number: &WhatsAppNumber) -> Vec<(Stops, Refusal)> {
        let (mut found, clock) = (Vec::new(), &self.clock);
        let account = self.account.as_ref();
        let locked = account.and_then(|account| account.locked_at);
        let locked = locked.or((number.state == "locked").then_some(number.state_at));
        let stopped = account.and_then(|account| account.stopped_until);
        let of_number = number.stopped_until.filter(|_| number.state == "stopped");
        if let Some(at) = locked {
            found.push((Stops::Locked, business::locked(at, clock)));
        } else if let Some(until) = self.ahead(stopped.max(of_number)) {
            found.push((Stops::Stopped, business::stopped(until, clock)));
        }
        if let Some(why) = account::disconnected(number, clock) {
            found.push((Stops::Disconnected, why));
        }
        if let Some(account) = account
            && account.pays_by.as_deref() == Some("money added")
            && account.money_left.is_some_and(|left| left <= 0)
        {
            found.push((Stops::NoMoney, business::money_used_up()));
        }
        found
    }

    /// What stops everything that goes out with this template.
    pub(in crate::whatsapp) fn of_template(&self, row: &WhatsAppTemplate) -> Vec<(Stops, Refusal)> {
        let (mut found, clock) = (Vec::new(), &self.clock);
        let account = self.account.as_ref();
        match (row.state.as_str(), row.sendable_again_at) {
            ("active", _) => {}
            ("paused", Some(again)) => {
                // Once the pause is over, Meta takes it before Blank hears of that.
                if let Some(again) = self.ahead(Some(again)) {
                    let why = templates::paused(row.state_at, again, clock);
                    found.push((Stops::TemplatePaused, why));
                }
            }
            ("disabled", _) => {
                let why = templates::disabled(row.state_at, clock);
                found.push((Stops::TemplateDisabled, why));
            }
            (state, _) => {
                let why = Refusal::at("template", format!("{} is {state}.", row.name));
                let stops = match state {
                    "paused" => Stops::TemplatePaused,
                    _ => Stops::TemplateNotActive,
                };
                found.push((stops, why.next(ANOTHER)));
            }
        }
        found.extend(
            self.flow_of(row)
                .map(|flow| (Stops::FlowStopped, business::flow_stopped(&flow))),
        );
        let stopped = account.and_then(|account| account.templates_stopped_until);
        if let Some(until) = self.ahead(stopped) {
            found.push((Stops::Stopped, business::templates_stopped(until, clock)));
        }
        let terms = account.is_some_and(|account| account.offer_terms_at.is_some());
        if row.category == "Marketing" && !terms && self.now >= TERMS_NEEDED_FROM {
            found.push((Stops::NoTerms, business::offer_terms()));
        }
        found
    }

    /// The flow behind a button of a template, when Meta stopped it.
    fn flow_of(&self, row: &WhatsAppTemplate) -> Option<String> {
        if self.stopped_flows.is_empty() {
            return None;
        }
        let buttons = template(row).buttons.into_iter();
        let mut flows = buttons.filter(|button| button.kind == ButtonKind::Flow);
        flows
            .find(|button| self.stopped_flows.contains(&button.value))
            .map(|button| button.value)
    }

    /// What stops every message to them, whatever it is.
    pub(super) fn in_the_way(&self, whom: &Whom) -> Vec<Refusal> {
        let found = self.of_number(&whom.number).into_iter();
        let found = found.map(|(_, why)| why);
        found.chain(self.of_chat(whom)).collect()
    }

    /// The same without what stops everything that the number sends.
    pub(super) fn of_chat(&self, whom: &Whom) -> Vec<Refusal> {
        let (Whom { chat, number, .. }, clock) = (whom, &self.clock);
        let mut found = Vec::new();
        if let Some(at) = chat.blocked_at {
            found.push(chats::blocked(at, &number.name, clock));
        }
        if let Some(at) = chat.code_changed_at {
            found.push(chats::code_changed(at, clock));
        }
        found.extend(whom.group.as_ref().and_then(|group| self.of_group(group)));
        found
    }

    fn of_group(&self, group: &WhatsAppGroup) -> Option<Refusal> {
        let nobody = || (group.people == 0).then(groups::nobody_joined);
        self.ended(group).or_else(nobody)
    }

    /// Why nothing happens in a group any more.
    pub(in crate::whatsapp) fn ended(&self, group: &WhatsAppGroup) -> Option<Refusal> {
        Some(match group.state.as_str() {
            "closed" => groups::closed(group.state_at, &self.clock),
            "deleted" | "deleting" => groups::deleted(group.state_at, &self.clock),
            _ => return None,
        })
    }

    /// Whether anything can be written, and not only a template.
    pub(super) fn open(&self, chat: &WhatsAppChat) -> bool {
        self.ahead(chat.can_write_until).is_some()
    }

    /// Why only a template gets through now, and not these messages.
    pub(super) fn only_a_template(&self, whom: &Whom, contents: &[&Content]) -> Option<Refusal> {
        let freely = || {
            whom.group.is_none()
                && without_template::allowed(self.account.as_ref(), &whom.number, self.now)
                && contents
                    .iter()
                    .all(|content| without_template::takes(content))
        };
        if self.open(&whom.chat) || freely() {
            return None;
        }
        Some(match &whom.group {
            // What stops a template too is said by itself.
            Some(group) if self.of_group(group).is_some() => return None,
            Some(group) => groups::only_a_template(u64::try_from(group.people).unwrap_or(0)),
            None => chats::only_a_template(),
        })
    }

    /// A moment that is still to come.
    pub(super) fn ahead(&self, until: Option<i64>) -> Option<i64> {
        until.filter(|until| *until > self.now)
    }
}
