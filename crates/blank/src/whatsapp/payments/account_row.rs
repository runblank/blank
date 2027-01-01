//! One account that takes payments, in Settings.

use blank_protocol::whatsapp::PaymentAccount;
use blank_theme::ActiveTheme;
use gpui::{Context, FontWeight, IntoElement, Render, Window, div, prelude::*};

use super::service_name;
use crate::whatsapp::{
    parts::{StateMark, StateTone},
    settings::setting_row,
};

/// The row of one account.
pub(super) struct AccountRow {
    pub(super) account: PaymentAccount,
}

impl AccountRow {
    pub(super) fn new(account: PaymentAccount) -> Self {
        Self { account }
    }

    pub(super) fn set_account(&mut self, account: PaymentAccount, cx: &mut Context<Self>) {
        if self.account != account {
            self.account = account;
            cx.notify();
        }
    }
}

impl Render for AccountRow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let account = &self.account;
        let service = service_name(&account.service);
        let under = match &account.upi_id {
            Some(upi_id) => format!("{service}, {upi_id}"),
            None => service.to_string(),
        };
        let named = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(account.name.clone()),
            )
            .child(div().truncate().text_color(colors.soft).child(under));
        let state = match (account.active, account.needs_testing) {
            (true, _) => StateMark::new(StateTone::Good, "Active"),
            (false, true) => StateMark::new(StateTone::Waits, "Needs testing"),
            (false, false) => StateMark::new(StateTone::Bad, "Needs connecting"),
        };
        setting_row(11.0, cx).child(named).child(state)
    }
}
