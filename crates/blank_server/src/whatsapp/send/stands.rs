//! What stands in the way of writing to somebody, before anything is sent: the number, the
//! account, its money, and the chat itself.

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppChat, WhatsAppGroup};
use blank_whatsapp::{
    Clock, Refusal,
    refusals::{business, chats, groups},
};

use super::whom::Whom;
use crate::{
    shared::unix_secs,
    whatsapp::functions::{Work, broke},
};

/// How things stand now, for one that is to be sent.
pub(super) struct Stands {
    pub(super) account: Option<WhatsAppAccount>,
    pub(super) clock: Clock,
    pub(super) now: i64,
}

impl Stands {
    pub(super) async fn now(work: &Work) -> Result<Stands, Vec<Refusal>> {
        // The account is Blank's own to know: whoever sends may not see all of it.
        let account = match work.shared.database() {
            Some(db) => db.whatsapp_account(WhatsAppBy::Blank).await,
            None => work.db.whatsapp_account(WhatsAppBy::Person).await,
        };
        Ok(Stands {
            account: account.map_err(broke)?,
            clock: Clock::of(Some(work.db.time_zone())),
            now: unix_secs() as i64,
        })
    }

    /// What stops every message to them, whatever it is.
    pub(super) fn in_the_way(&self, whom: &Whom) -> Vec<Refusal> {
        let (mut found, clock) = (Vec::new(), &self.clock);
        let Whom { chat, number, .. } = whom;
        let locked = self.account.as_ref().and_then(|account| account.locked_at);
        let locked = locked.or((number.state == "locked").then_some(number.state_at));
        let stopped = self
            .account
            .as_ref()
            .and_then(|account| account.stopped_until);
        let of_number = number.stopped_until.filter(|_| number.state == "stopped");
        if let Some(at) = locked {
            found.push(business::locked(at, clock));
        } else if let Some(until) = self.ahead(stopped.max(of_number)) {
            found.push(business::stopped(until, clock));
        }
        if number.state == "disconnected" {
            found.push(business::disconnected(&number.name, number.state_at, clock));
        }
        if let Some(account) = &self.account
            && account.pays_by.as_deref() == Some("money added")
            && account.money_left.is_some_and(|left| left <= 0)
        {
            found.push(business::money_used_up());
        }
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
        Some(match group.state.as_str() {
            "closed" => groups::closed(group.state_at, &self.clock),
            "deleted" | "deleting" => groups::deleted(group.state_at, &self.clock),
            _ if group.people == 0 => groups::nobody_joined(),
            _ => return None,
        })
    }

    /// Whether anything can be written, and not only a template.
    pub(super) fn open(&self, chat: &WhatsAppChat) -> bool {
        self.ahead(chat.can_write_until).is_some()
    }

    /// Why only a template gets through now.
    pub(super) fn only_a_template(&self, whom: &Whom) -> Option<Refusal> {
        if self.open(&whom.chat) {
            return None;
        }
        Some(match &whom.group {
            Some(group) => groups::only_a_template(u64::try_from(group.people).unwrap_or(0)),
            None => chats::only_a_template(),
        })
    }

    /// A moment that is still to come.
    pub(super) fn ahead(&self, until: Option<i64>) -> Option<i64> {
        until.filter(|until| *until > self.now)
    }
}
