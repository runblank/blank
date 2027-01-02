//! The line over the list of campaigns: the search field, the tabs, the filters and how many
//! there are.

use blank_protocol::whatsapp::CampaignTab;
use blank_ui::{PickChoice, Segmented};
use gpui::{App, Context, Div, Entity, SharedString, Window, prelude::*, px};

use super::list::CampaignList;
use crate::whatsapp::parts::{
    Filter, SpanChoice, amount::count, bar_choices, filter_bar, list_count,
};

/// The room the line needs without how many there are.
const LINE: f32 = 770.0;

const TABS: [(CampaignTab, &str); 4] = [
    (CampaignTab::All, "All"),
    (CampaignTab::Scheduled, "Scheduled"),
    (CampaignTab::Sent, "Sent"),
    (CampaignTab::Drafts, "Drafts"),
];

/// The name of a tab, by which the row of tabs knows it too.
pub(super) fn tab_name(tab: CampaignTab) -> &'static str {
    let named = TABS.iter().find(|(known, _)| *known == tab);
    named.map_or("All", |(_, name)| name)
}

pub(super) fn tab_named(name: &str) -> Option<CampaignTab> {
    let named = TABS.iter().find(|(_, known)| *known == name);
    named.map(|(tab, _)| *tab)
}

pub(super) fn tabs(tab: CampaignTab, cx: &mut App) -> Entity<Segmented> {
    let choices = TABS.map(|(_, name)| PickChoice::new(name, name));
    cx.new(|cx| {
        Segmented::new(cx)
            .like_field()
            .with_choices(choices.to_vec())
            .with_chosen(tab_name(tab))
    })
}

/// The filters over a tab. A draft has no day yet, and a scheduled campaign one to come.
pub(super) fn filters_offered(tab: CampaignTab) -> Vec<Filter> {
    let mut filters = vec![
        Filter::values("number", "From"),
        Filter::values("list", "Audience"),
    ];
    match tab {
        CampaignTab::Drafts => {}
        CampaignTab::Scheduled => {
            let next = |words: &'static str, days| SpanChoice::between(words, 0, days);
            let spans = vec![next("Next 7 days", 7), next("Next 30 days", 30)];
            filters.push(Filter::values("goes_out_at", "Date").spans(spans));
        }
        CampaignTab::All | CampaignTab::Sent => filters.push(Filter::days("goes_out_at", "Date")),
    }
    filters
}

impl CampaignList {
    /// What stands in place of the rows when there are none.
    pub(super) fn words_when_empty(&self) -> &'static str {
        let never = self.known.is_some_and(|known| known.all == 0);
        match self.tab {
            CampaignTab::Scheduled if never => "Nothing scheduled.",
            CampaignTab::Drafts if never => "No drafts.",
            CampaignTab::All | CampaignTab::Sent if never => "No campaigns yet.",
            _ => "Nothing found.",
        }
    }

    /// Writes beside the tabs how many campaigns wait for their time and how many are drafts.
    pub(super) fn count_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let counts = store.read(cx).whatsapp_counts();
        let counted = Some((counts.scheduled, counts.drafts));
        if self.counted == counted {
            return;
        }
        self.counted = counted;
        self.tabs.update(cx, |tabs, cx| {
            for (name, number) in [("Scheduled", counts.scheduled), ("Drafts", counts.drafts)] {
                tabs.set_count(name, Some(count(number).into()), cx);
            }
        });
    }

    pub(super) fn bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        // The line with the pages says it too, and a side panel leaves no room for it.
        let hidden = self.pages.read(cx).is_shown() || self.beside.is_some();
        let known = self.known.filter(|_| !hidden);
        let words = known.map(|known| -> SharedString {
            match known.total == known.all {
                true if known.all == 1 => "1 campaign".into(),
                true => format!("{} campaigns", count(known.all)).into(),
                false => format!("{} of {}", count(known.total), count(known.all)).into(),
            }
        });
        let first = vec![
            self.find.clone().into_any_element(),
            bar_choices(&self.tabs),
        ];
        let words = words.map(|words| list_count(words, cx));
        let room = self.table.read(cx).width(window);
        filter_bar(first, &self.filters, words, room, LINE)
            // Beside a panel the filters stay in one line for as long as they can.
            .when(self.beside.is_some(), |bar| bar.pr(px(10.0)))
    }
}
