//! A campaign where Meta chooses who gets it: how it stands, what it has spent of its budget,
//! and what came of it.

use blank_protocol::whatsapp::{Campaign, CampaignState, LooksFor, MetaChooses};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{
    Money,
    failures::{CampaignTrouble, WayOut},
};
use gpui::{App, Div, FontWeight, SharedString, div, prelude::*, px, relative};

use super::{
    CampaignPanel, Shown,
    figures::{figure, figure_line},
};
use crate::whatsapp::{
    CampaignStart, Place,
    parts::{
        Help, Notice, NoticeSign, When,
        amount::{count, money, price},
        tap_words,
    },
};

/// Where Meta shows the pixels of a business.
const PIXEL_PAGE: &str = "https://business.facebook.com/events_manager2/";

/// Whether the campaign has begun and can still go on.
pub(super) fn is_live(state: CampaignState) -> bool {
    matches!(
        state,
        CampaignState::Sending | CampaignState::Stopped | CampaignState::Paused
    )
}

/// What a person calls the goal of a campaign.
pub fn goal(looks_for: LooksFor) -> &'static str {
    match looks_for {
        LooksFor::MostDeliveries => "Most deliveries",
        LooksFor::MostLinkTaps => "Most link taps",
    }
}

impl CampaignPanel {
    /// Why it doesn't go on, or when it begins.
    pub(super) fn chosen_notice(&self, shown: &Shown, chooses: &MetaChooses) -> Option<Notice> {
        let campaign = &shown.campaign;
        let state = campaign.line.state;
        let code = campaign.why.as_deref().unwrap_or_default();
        let trouble = CampaignTrouble::of(code).filter(|_| state != CampaignState::Finished);
        if let Some(CampaignTrouble { why, way_out, .. }) = trouble {
            let out = way_out.and_then(|out| self.way_out(out, code, shown));
            let notice = Notice::new(why);
            return Some(match out {
                Some(button) => notice.button(button),
                None => notice,
            });
        }
        let starts = When::at(chooses.starts).full_date_and_time();
        let words = match state {
            CampaignState::InReview => format!(
                "Meta is reviewing the message. It starts on {starts} if the review is done by \
                 then."
            ),
            CampaignState::Scheduled => {
                format!("Meta approved the message. It starts on {starts}.")
            }
            _ => return None,
        };
        Some(Notice::new(words).sign(NoticeSign::Clock))
    }

    /// The button for what helps against a trouble.
    fn way_out(&self, out: WayOut, code: &str, shown: &Shown) -> Option<Button> {
        let id = "campaign-way-out";
        let frame = self.frame.clone();
        Some(match out {
            WayOut::OpenMeta => {
                let code = code.to_string();
                Button::new(id, out.words()).on_click(move |_, _, cx| match code.as_str() {
                    "DISABLED_PIXEL_OPTIMIZATION" => cx.open_url(PIXEL_PAGE),
                    code if code.starts_with("WABA_") => Help::Review.open(&frame, cx),
                    _ => Help::AddCard.open(&frame, cx),
                })
            }
            WayOut::ChangeAudience => {
                let start = CampaignStart::Edit(self.campaign.clone());
                frame.opens(id, out.words(), Place::CampaignForm { start })
            }
            WayOut::EditTemplate => self.edit_template(shown.template.as_ref()?),
        })
    }

    /// When it goes out and to whom, its budget, and its figures once it began.
    pub(super) fn chosen_figures(
        &self,
        shown: &Shown,
        chooses: &MetaChooses,
        cx: &App,
    ) -> Vec<Div> {
        let Campaign { line, tapped, .. } = &shown.campaign;
        let about = div()
            .flex_none()
            .pt(px(12.0))
            .px(px(20.0))
            .text_color(cx.theme().colors.soft)
            .child(when_and_to_whom(&shown.campaign, chooses));
        let mut lines = vec![about, budget(chooses, cx)];
        if !is_live(line.state) && line.state != CampaignState::Finished {
            return lines;
        }
        let Money { amount, currency } = &chooses.spent;
        let each = i64::try_from(*tapped).ok().filter(|taps| *taps > 0);
        let each = each.map(|taps| price((amount + taps / 2) / taps, currency));
        let template = shown.template.as_ref().map(|found| &found.template);
        let figures = [
            (count(line.sent), "Sent"),
            (count(line.delivered), "Delivered"),
            (count(line.read), "Read"),
            (count(*tapped), template.map_or("Link taps", tap_words)),
            (each.unwrap_or_default(), "Each tap"),
        ];
        let figures = figures.map(|(number, words)| figure(number, words, cx));
        lines.push(figure_line().justify_between().children(figures));
        lines
    }
}

fn when_and_to_whom(campaign: &Campaign, chooses: &MetaChooses) -> String {
    let from = When::at(chooses.starts).full_date_and_time();
    let to = match chooses.ends {
        Some(ends) => When::at(ends).full_date_and_time(),
        None => "the day you stop it".to_string(),
    };
    let mut words = format!("{from} to {to}, from {}", campaign.line.number);
    if let Some(audience) = &campaign.line.audience {
        words += &format!(" to {audience}");
    }
    words
}

/// How much of the budget is spent, and what Meta looks for with it.
fn budget(chooses: &MetaChooses, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let Money { amount, currency } = &chooses.spent;
    let unit = Money::of(1.0, currency).map_or(1, |unit| unit.amount.max(1));
    let spent = money((amount + unit / 2) / unit * unit, currency);
    let whole = money(chooses.budget.amount, &chooses.budget.currency);
    let today = if chooses.each_day { " today" } else { "" };
    let share = *amount as f32 / chooses.budget.amount.max(1) as f32;
    let strong = div().font_weight(FontWeight::SEMIBOLD);
    let words = div()
        .flex()
        .gap(px(5.0))
        .mb(px(7.0))
        .text_color(colors.soft)
        .child(strong.text_color(colors.ink).child(spent))
        .child(SharedString::from(format!("of {whole}{today}")))
        .child(div().ml_auto().child(goal(chooses.looks_for)));
    let part = div()
        .h_full()
        .w(relative(share.clamp(0.0, 1.0)))
        .rounded(px(3.0))
        .bg(colors.main);
    let bar = div().h(px(6.0)).rounded(px(3.0)).bg(colors.fill);
    div()
        .flex_none()
        .pt(px(12.0))
        .px(px(20.0))
        .pb(px(4.0))
        .child(words)
        .child(bar.child(part))
}
