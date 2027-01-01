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
mod sign_in;
pub mod update_order;
pub mod value;

use std::time::Duration;

use blank_protocol::{
    Nothing, call,
    whatsapp::{ByName, Part, PaymentAccounts, WhatsAppNews},
};
use blank_ui::{Button, icons};
use blank_whatsapp::{
    BY_UPI, Refusal, payment_company,
    refusals::selling::{accept_payment_terms, not_connected},
};
use gpui::{Context, Entity, IntoElement, Render, Task, Window, div, prelude::*, px};

use self::{account_row::AccountRow, sign_in::sign_in};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{self, Notice},
    persons_step::MANAGER_PAGE,
    settings::setting_row,
};

/// Meta takes payments in a chat only in rupees.
pub const CURRENCY: &str = "INR";

/// The payment companies to choose from, by Meta's words for them.
const COMPANIES: [&str; 4] = ["razorpay", "payu", "billdesk", "zaakpay"];

/// How often the accounts are read again while somebody is at Meta or a payment company to get
/// one going, and how many times at most, which is a quarter of an hour.
const LOOKS_EVERY: Duration = Duration::from_secs(5);
const LOOKS: usize = 180;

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
    /// The page to sign in on is being asked for.
    connecting: Option<Task<()>>,
    /// The accounts are read again and again until they can take payments.
    looking: Option<Task<()>>,
}

impl PaymentsView {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            terms_accepted: None,
            terms_at: None,
            rows: Vec::new(),
            reading: None,
            connecting: None,
            looking: None,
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
        let mut new_one_waits = false;
        for account in told.accounts {
            let same = |row: &&Entity<AccountRow>| row.read(cx).account.name == account.name;
            let before = old.iter().find(same).cloned();
            new_one_waits |= before.is_none() && !account.active;
            let row = match before {
                Some(row) => {
                    row.update(cx, |row, cx| row.set_account(account, cx));
                    row
                }
                None => cx.new(|_| AccountRow::new(account, self.frame.clone())),
            };
            self.rows.push(row);
        }
        if new_one_waits {
            self.look_again(cx);
        }
        cx.notify();
    }

    /// Reads the accounts every few seconds while something has to be done for them elsewhere.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.looking = Some(cx.spawn(async move |this, cx| {
            for _ in 0..LOOKS {
                cx.background_executor().timer(LOOKS_EVERY).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.read(cx);
                    let mut rows = this.rows.iter();
                    this.terms_accepted != Some(true)
                        || rows.any(|row| !row.read(cx).account.active)
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// Opens the page where somebody signs in to the payment company of this account.
    fn connect(&mut self, name: String, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        let with = ByName { name: name.clone() };
        let came = move |this: &mut Self, refused: Vec<Refusal>, cx: &mut Context<Self>| {
            this.connecting = None;
            let first = refused.into_iter().next().map(|refusal| refusal.why);
            // The notice says that one.
            let failure = first.filter(|why| *why != accept_payment_terms().why);
            let mut rows = this.rows.iter();
            if let Some(row) = rows.find(|row| row.read(cx).account.name == name) {
                row.update(cx, |row, cx| row.set_failure(failure, cx));
            }
            this.look_again(cx);
            cx.notify();
        };
        let asked = sign_in::<call::WhatsAppConnectPaymentAccount, _>(&frame, with, cx, came);
        self.connecting = Some(asked);
        cx.notify();
    }

    /// What has to be done before payments come in, and the button that does it.
    fn notice(&self, cx: &Context<Self>) -> Option<Notice> {
        if !self.terms_accepted? {
            let open = Button::new("open-meta", "Open Meta");
            let open = open.on_click(cx.listener(|this, _, _, cx| {
                cx.open_url(this.terms_at.as_deref().unwrap_or(MANAGER_PAGE));
                this.look_again(cx);
            }));
            return Some(Notice::new(accept_payment_terms().why).button(open));
        }
        let mut rows = self.rows.iter().map(|row| &row.read(cx).account);
        let account = rows.find(|account| !account.active && !account.needs_testing)?;
        let name = account.name.clone();
        let words = not_connected(&name, service_name(&account.service)).why;
        let connect = Button::new("connect-account", "Connect");
        let connect = connect.disabled(self.connecting.is_some());
        let connect =
            connect.on_click(cx.listener(move |this, _, _, cx| this.connect(name.clone(), cx)));
        Some(Notice::new(words).button(connect))
    }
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
