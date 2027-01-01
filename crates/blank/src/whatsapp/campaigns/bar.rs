//! The line over the list of campaigns: the search field, the filters and how many there are.

use gpui::{Context, Div, SharedString, prelude::*};

use super::list::CampaignList;
use crate::whatsapp::parts::{Filter, amount::count, list_bar, list_count};

/// The filters over the list.
pub(super) fn filters_offered() -> Vec<Filter> {
    vec![
        Filter::values("number", "From"),
        Filter::values("list", "Audience"),
        Filter::days("goes_out_at", "Date"),
    ]
}

impl CampaignList {
    pub(super) fn bar(&self, cx: &Context<Self>) -> Div {
        // The line with the pages says it too.
        let hidden = self.pages.read(cx).is_shown();
        let known = self.known.filter(|_| !hidden);
        let words = known.map(|known| -> SharedString {
            match known.total == known.all {
                true if known.all == 1 => "1 campaign".into(),
                true => format!("{} campaigns", count(known.all)).into(),
                false => format!("{} of {}", count(known.total), count(known.all)).into(),
            }
        });
        list_bar()
            .child(self.find.clone())
            .child(self.filters.clone())
            .children(words.map(|words| list_count(words, cx)))
    }
}
