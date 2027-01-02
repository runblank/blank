//! What belongs to all numbers, in Settings: the account at Meta, payments, the details of the
//! business, offers and AI replies, which are coming soon.

use blank_protocol::{
    Nothing,
    call::{self, Method},
    whatsapp::{BusinessDetails, Offers, Part, PaymentAccounts, Problem, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::sizes::CONTROL_HEIGHT;
use gpui::{Context, Div, FontWeight, Render, SharedString, Window, div, prelude::*, px};

use super::setting_row;
use crate::whatsapp::{Frame, Place, account::belongs_here};

/// The rows under the numbers. What the server hasn't said yet is left out.
pub(super) struct AccountRows {
    frame: Frame,
    payments: Option<PaymentAccounts>,
    /// The details, and nothing inside when nobody has filled them in.
    details: Option<Option<BusinessDetails>>,
    offers: Option<Offers>,
}

impl AccountRows {
    pub(super) fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let this = Self {
            frame,
            payments: None,
            details: None,
            offers: None,
        };
        this.read_payments(cx);
        this.read_offers(cx);
        this
    }

    /// Reads again what changed.
    pub(super) fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let changed = |part| news.parts.contains(&part);
        if changed(Part::Payments) || changed(Part::Catalog) {
            self.read_payments(cx);
        }
        if changed(Part::Offers) {
            self.read_offers(cx);
        }
    }

    fn read_payments(&self, cx: &mut Context<Self>) {
        self.read::<call::WhatsAppPaymentAccounts>(cx, |this, told| this.payments = Some(told));
        self.read::<call::WhatsAppBusinessDetails>(cx, |this, told| this.details = Some(told));
    }

    fn read_offers(&self, cx: &mut Context<Self>) {
        self.read::<call::WhatsAppOffers>(cx, |this, told| this.offers = Some(told));
    }

    fn read<M: Method<Params = Nothing>>(
        &self,
        cx: &mut Context<Self>,
        keep: impl FnOnce(&mut Self, M::Answer) + 'static,
    ) where
        M::Answer: Send + 'static,
    {
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) = store.and_then(|store| store.whatsapp_ask::<M>(Nothing {}, cx)) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Ok(told) = asked.await {
                this.update(cx, |this, cx| {
                    keep(this, told);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// How many things are to be fixed at Meta.
    fn to_fix(&self, cx: &Context<Self>) -> Option<String> {
        let standing = self.frame.store()?.read(cx).whatsapp()?;
        let counts =
            |problem: &&Problem| belongs_here(problem) || matches!(problem, Problem::NotVerified);
        match standing.problems.iter().filter(counts).count() {
            0 => None,
            1 => Some("1 problem to fix".to_string()),
            many => Some(format!("{many} problems to fix")),
        }
    }

    /// One row: its name, a few quiet words under it and the button that opens it.
    fn row(
        &self,
        name: &'static str,
        words: Option<impl Into<SharedString>>,
        button: &'static str,
        place: Place,
        cx: &Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let words = words.map(|words| {
            let words: SharedString = words.into();
            div().truncate().text_color(colors.soft).child(words)
        });
        let named = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(name),
            )
            .children(words);
        let button = self.frame.opens(name, button, place).plain().full();
        setting_row(12.0, cx)
            .child(named)
            .child(div().flex_none().min_w(px(64.0)).child(button))
    }

    /// One row whose place at the right says that there is nothing to open yet.
    fn coming_soon(&self, name: &'static str, words: &'static str, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let named = div().flex_1().min_w_0().child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(name),
        );
        let soon = div()
            .flex()
            .w_full()
            .items_center()
            .justify_end()
            .h(px(CONTROL_HEIGHT))
            .text_color(colors.soft)
            .child(words);
        setting_row(12.0, cx)
            .child(named)
            .child(div().flex_none().min_w(px(64.0)).child(soon))
    }
}

/// Where payments go, in a few words.
fn payments_words(payments: &PaymentAccounts) -> String {
    if !payments.terms_accepted {
        return "Not set up".to_string();
    }
    let active = payments.accounts.iter().filter(|account| account.active);
    let names: Vec<&str> = active.map(|account| account.name.as_str()).collect();
    if names.is_empty() {
        return "Nothing connected".to_string();
    }
    names.join(" and ")
}

impl Render for AccountRows {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let payments = self.payments.as_ref().map(payments_words);
        let (details, fill_in) = match &self.details {
            None => (None, "Edit"),
            Some(None) => (Some("Needed to sell in India".to_string()), "Fill in"),
            Some(Some(details)) => (Some(details.legal_name.clone()), "Edit"),
        };
        let offers = self.offers.as_ref();
        let no_terms = offers.is_some_and(|offers| offers.terms_accepted_at.is_none());
        let no_terms = no_terms.then_some("Terms not accepted");
        let to_fix = self.to_fix(cx);
        div()
            .mt(px(22.0))
            .border_t_1()
            .border_color(cx.theme().colors.line)
            .child(self.row("Account at Meta", to_fix, "Open", Place::AccountAtMeta, cx))
            .child(self.row("Payments", payments, "Set up", Place::Payments, cx))
            .child(self.row(
                "Business details",
                details,
                fill_in,
                Place::BusinessDetails,
                cx,
            ))
            .child(self.row("Offers", no_terms, "Open", Place::Offers, cx))
            .child(self.coming_soon("AI replies", "Coming soon", cx))
    }
}
