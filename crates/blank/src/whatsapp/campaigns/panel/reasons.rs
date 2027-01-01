//! Why messages of a campaign did not arrive, each with its number of people.

use blank_protocol::whatsapp::{Campaign, WhyNot};
use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTROL};
use gpui::{App, Div, FontWeight, Stateful, div, prelude::*, px, svg};

use super::CampaignPanel;
use crate::whatsapp::{
    Place,
    parts::{amount::count, why_words},
};

/// Every reason in the order of the list: the name of its page.
const REASONS: [(WhyNot, &str); 6] = [
    (WhyNot::NotOnWhatsApp, "not_on_whats_app"),
    (WhyNot::HeldBack, "held_back"),
    (WhyNot::OffersStopped, "offers_stopped"),
    (WhyNot::Price, "price"),
    (WhyNot::OfferEnded, "offer_ended"),
    (WhyNot::Other, "other"),
];

impl CampaignPanel {
    /// The box with the reasons. A click on one shows who these people are.
    pub(super) fn reasons(&self, campaign: &Campaign, cx: &App) -> Option<Div> {
        let colors = cx.theme().colors;
        let people = |why| {
            let mut found = campaign.not_delivered.iter();
            let found = found.find(|reason| reason.why == why)?;
            (found.count > 0).then_some(found.count)
        };
        let rows = REASONS
            .into_iter()
            .filter_map(|(why, page)| Some(self.reason(why, page, people(why)?, cx)));
        let rows: Vec<_> = rows
            .enumerate()
            .map(|(at, row)| row.when(at > 0, |row| row.border_t_1().border_color(colors.line)))
            .collect();
        if rows.is_empty() {
            return None;
        }
        Some(
            div()
                .flex_none()
                .mt(px(8.0))
                .mx(px(20.0))
                .rounded(px(CORNER_CONTROL))
                .border_1()
                .border_color(colors.line)
                .bg(colors.bg)
                .overflow_hidden()
                .children(rows),
        )
    }

    fn reason(&self, why: WhyNot, page: &'static str, people: u64, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let icon = |icon| svg().data(icon).flex_none().size(px(14.0));
        let frame = self.frame.clone();
        let missed = Place::Missed {
            campaign: self.campaign.clone(),
            why: page.to_string(),
        };
        // Whoever was left out has no message in a chat that could open.
        let opens = why != WhyNot::OfferEnded;
        let go = icon(icons::CHEVRON_RIGHT).text_color(colors.soft);
        div()
            .id(page)
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(32.0))
            .pl(px(10.0))
            .pr(px(8.0))
            .when(opens, |row| {
                row.cursor_pointer()
                    .hover(move |style| style.bg(colors.btn_over))
                    .on_click(move |_, _, cx| frame.open(missed.clone(), cx))
            })
            .child(icon(icons::CIRCLE_ALERT).text_color(colors.bad))
            .child(div().flex_1().child(why_words(why)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(count(people)))
            .child(go.when(!opens, |go| go.invisible()))
    }
}
