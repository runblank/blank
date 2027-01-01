//! Payments in Settings: the accounts that take them.

mod account_row;
pub mod add;
pub mod ask;
mod ask_fields;
mod asked;
pub mod order;
pub mod order_card;
pub mod order_menu;
mod outgoing;
mod refund;
pub mod update_order;
pub mod value;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, PaymentAccount, PaymentAccounts, WhatsAppNews},
};
use blank_ui::{Button, icons};
use blank_whatsapp::{BY_UPI, payment_company};
use gpui::{Context, Entity, IntoElement, Render, Task, Window, div, prelude::*, px};

use self::account_row::AccountRow;
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{self, Notice},
    persons_step::MANAGER_PAGE,
    settings::setting_row,
};

/// Meta takes payments in a chat only in rupees.
pub const CURRENCY: &str = "INR";

/// What a way to take payments is called, by Meta's word for it.
fn service_name(service: &str) -> &str {
    match service {
        BY_UPI => "UPI ID",
        company => payment_company(company),
    }
}

/// All accounts that take payments.
pub struct PaymentsView {
    frame: Frame,
    /// Meta's terms for payments are accepted. Missing until that was read.
    terms_accepted: Option<bool>,
    /// Where somebody accepts them, when Meta said it.
    terms_at: Option<String>,
    rows: Vec<Entity<AccountRow>>,
    reading: Option<Task<()>>,
}

impl PaymentsView {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            terms_accepted: None,
            terms_at: None,
            rows: Vec::new(),
            reading: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        self.reading =
            parts::ask::<call::WhatsAppPaymentAccounts, _>(&frame, Nothing {}, cx, Self::take);
    }

    /// Gives every account its row. What somebody does in a row goes on.
    fn take(&mut self, told: PaymentAccounts, cx: &mut Context<Self>) {
        self.terms_accepted = Some(told.terms_accepted);
        self.terms_at = told.terms_at;
        let old = std::mem::take(&mut self.rows);
        for account in told.accounts {
            let same = |row: &&Entity<AccountRow>| row.read(cx).account.name == account.name;
            let row = match old.iter().find(same).cloned() {
                Some(row) => {
                    row.update(cx, |row, cx| row.set_account(account, cx));
                    row
                }
                None => cx.new(|_| AccountRow::new(account, self.frame.clone())),
            };
            self.rows.push(row);
        }
        cx.notify();
    }

    /// What has to be done before payments come in, and the button that does it.
    fn notice(&self, cx: &Context<Self>) -> Option<Notice> {
        if !self.terms_accepted? {
            let words = "Accept the WhatsApp Payments terms at Meta first.";
            let open = Button::new("open-meta", "Open Meta");
            let page = self.terms_at.clone();
            let page = page.unwrap_or_else(|| MANAGER_PAGE.to_string());
            let open = open.on_click(move |_, _, cx| cx.open_url(&page));
            return Some(Notice::new(words).button(open));
        }
        let mut rows = self.rows.iter().map(|row| &row.read(cx).account);
        let waits = rows.find(|account| !account.active && !account.needs_testing);
        waits.map(not_connected)
    }
}

/// Says that somebody has to sign in to a payment service first.
fn not_connected(account: &PaymentAccount) -> Notice {
    let service = service_name(&account.service);
    Notice::new(blank_whatsapp::refusals::selling::not_connected(&account.name, service).why)
}

impl PlaceView for PaymentsView {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Payments) {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let rows = self.rows.iter();
        let open = |row: &&Entity<AccountRow>| row.update(cx, |row, cx| row.dismiss(cx));
        rows.filter(open).count() > 0
    }
}

impl Render for PaymentsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        let Some(terms_accepted) = self.terms_accepted else {
            return page;
        };
        let notice = self.notice(cx);
        let add = self.frame.opens("add-payments", "Add", Place::AddPayments);
        let add = add.plain().icon(icons::PLUS).disabled(!terms_accepted);
        page.children(notice.map(|notice| div().mb(px(4.0)).child(notice)))
            .children(self.rows.iter().cloned())
            .child(setting_row(11.0, cx).child(add))
    }
}
