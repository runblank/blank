//! What stands over the campaigns while Meta has stopped them: until when, and which of the
//! scheduled ones won't go out.

use blank_core::{ListQuery, SortBy};
use blank_protocol::{
    call,
    whatsapp::{CampaignTab, CampaignsOf, ListOf, MOST_ROWS, Problem, Standing},
};
use gpui::{Context, Div, div, prelude::*, px};

use super::CampaignsView;
use crate::whatsapp::parts::{Trouble, When, amount::count};

/// The scheduled campaigns that fall into the time Meta has stopped: how many there are, and
/// the first one with its time.
pub(super) struct Held {
    count: u64,
    first: (String, i64),
}

/// Until when no campaign goes out. `None` while they go out, and the end of time for a locked
/// account.
pub fn stopped_until(standing: &Standing) -> Option<i64> {
    standing.problems.iter().find_map(|problem| match problem {
        Problem::Locked { .. } => Some(i64::MAX),
        Problem::MessagesStopped { until } | Problem::TemplatesStopped { until } => Some(*until),
        _ => None,
    })
}

impl CampaignsView {
    fn standing<'a>(&self, cx: &'a Context<Self>) -> Option<&'a Standing> {
        self.frame.store()?.read(cx).whatsapp()
    }

    /// Takes until when Meta has stopped the campaigns, when that is another time now.
    pub(super) fn meet_standing(&mut self, cx: &mut Context<Self>) {
        let until = self.standing(cx).and_then(stopped_until);
        if until != self.stopped_until {
            self.stopped_until = until;
            self.read_held(cx);
        }
    }

    /// Reads which campaigns won't go out.
    pub(super) fn read_held(&mut self, cx: &mut Context<Self>) {
        let Some(until) = self.stopped_until else {
            self.held = None;
            return;
        };
        let sort = SortBy {
            column: "goes_out_at".to_string(),
            descending: false,
        };
        let asked = CampaignsOf {
            tab: CampaignTab::Scheduled,
            list: ListOf {
                find: ListQuery {
                    sort: Some(sort),
                    ..ListQuery::default()
                },
                from: 0,
                count: MOST_ROWS,
            },
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(found) =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppCampaigns>(asked, cx))
        else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let Ok(found) = found.await else {
                tracing::warn!("the scheduled campaigns could not be read");
                return;
            };
            let all = found.total.max(found.rows.len() as u64);
            let rows = found.rows.len();
            let times = found.rows.into_iter();
            let mut held = times
                .filter_map(|line| Some((line.name, line.at?)))
                .take_while(|(_, at)| *at < until);
            let held = held.next().map(|first| {
                let count = 1 + held.count();
                // Everything that was read is held, so the rest may be too.
                let count = if count == rows { all } else { count as u64 };
                Held { count, first }
            });
            this.update(cx, |this, cx| {
                this.held = held;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The notice over the campaigns while Meta has stopped them.
    pub(super) fn stopped(&self, cx: &Context<Self>) -> Option<Div> {
        let mut trouble = Trouble::of_account(self.standing(cx)?)?;
        match &self.held {
            None => {}
            Some(Held {
                count: 1,
                first: (name, at),
            }) => {
                let on = When::at(*at).full_date();
                trouble.words += &format!(" {name}, set for {on}, won't go out.");
            }
            Some(held) => {
                let held = count(held.count);
                trouble.words += &format!(" {held} scheduled campaigns won't go out.");
            }
        }
        let notice = trouble.notice(&self.frame);
        let room = div().flex_none().ml(px(26.0)).mr(px(20.0)).mb(px(12.0));
        Some(room.child(notice))
    }
}
