//! The account at Meta: what it allows, how it is paid and how each number stands.

pub mod blue_tick;
mod new_pin;
mod people_a_day;
pub mod pin_and_storage;
mod problems;
mod seen;
mod table;
pub mod username;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Account, Part, Paying, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::Refusal;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};

pub use self::problems::belongs_here;
use self::{people_a_day::people_a_day, problems::notices, table::table};
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{Help, When, amount::money, ask},
    settings::setting_row,
};

/// The room above and under what stands in a row.
const ROOM: f32 = 11.0;

/// How wide the reason at the top of a page gets.
const REASON_WIDTH: f32 = 440.0;

/// The account at Meta.
pub struct AccountView {
    frame: Frame,
    /// How it stands, once it was read.
    account: Option<Account>,
    reading: Option<Task<()>>,
    _standing: Option<Subscription>,
}

impl AccountView {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let standing = store.map(|store| cx.observe(&store, |_, _, cx| cx.notify()));
        let mut this = Self {
            frame,
            account: None,
            reading: None,
            _standing: standing,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let take = |this: &mut Self, account, cx: &mut Context<Self>| {
            this.account = account;
            cx.notify();
        };
        let asked = ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, take);
        self.reading = asked;
    }

    /// Whose account it is, and since when Meta has verified the business.
    fn business(&self, account: &Account, cx: &App) -> Div {
        let Some(at) = account.verified_at else {
            let verify = Help::Verify.button(&self.frame);
            return row(
                "Business",
                Some("Not verified yet".into()),
                Some(verify),
                cx,
            );
        };
        let day = When::at(at).full_date();
        let words = format!("{}, verified on {day}", account.business);
        row("Business", Some(words.into()), None, cx)
    }

    /// How Meta gets its money.
    fn paying(&self, account: &Account, cx: &App) -> Div {
        let (words, help) = match &account.paying {
            Paying::Unknown => (None, Help::Pay),
            Paying::Card { ends_in: None } => (Some("Invoice every month".to_string()), Help::Pay),
            Paying::Card {
                ends_in: Some(digits),
            } => {
                let words = format!("Card ending in {digits}, invoice every month");
                (Some(words), Help::Pay)
            }
            Paying::Added { left } => {
                let left = money(left.amount, &left.currency);
                (
                    Some(format!("Money added by UPI, {left} left")),
                    Help::AddMoney,
                )
            }
        };
        let adds = help == Help::AddMoney;
        let frame = self.frame.clone();
        let button = Button::new("account-pays", if adds { "Add money" } else { help.name() });
        let button = button.on_click(move |_, _, cx| help.open(&frame, cx));
        row("Paying Meta", words.map(Into::into), Some(button), cx)
    }
}

/// Why something was refused, beside the button at the top of a page that asked for it. Meta's
/// own words can be long and take two lines.
fn refused_words(refused: &Refusal, cx: &App) -> AnyElement {
    div()
        .max_w(px(REASON_WIDTH))
        .mr(px(2.0))
        .line_clamp(2)
        .text_strong()
        .text_color(cx.theme().colors.bad)
        .child(refused.why.clone())
        .into_any_element()
}

/// What a row is about, and how it stands.
fn named_words(name: &'static str, stands: Option<SharedString>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_1()
        .min_w_0()
        .text_color(colors.soft)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(name),
        )
        .children(stands.map(|stands| div().truncate().child(stands)))
}

/// One row of the page: what it is about, how it stands and what can be done.
fn row(name: &'static str, stands: Option<SharedString>, button: Option<Button>, cx: &App) -> Div {
    setting_row(ROOM, cx)
        .child(named_words(name, stands, cx))
        .children(button.map(Button::plain))
}

impl PlaceView for AccountView {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let mine = |part| news.parts.contains(&part);
        if mine(Part::Standing) || mine(Part::Number) {
            self.read(cx);
        }
    }
}

impl Render for AccountView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        let Some(account) = &self.account else {
            return page;
        };
        let store = self.frame.store();
        let standing = store.and_then(|store| store.read(cx).whatsapp());
        let problems = standing.map_or(&[][..], |standing| &standing.problems);
        let notices = notices(problems, &self.frame);
        page.when(!notices.is_empty(), |this| {
            let notices = div().flex().flex_col().gap(px(12.0)).children(notices);
            this.child(notices.mb(px(4.0)))
        })
        .child(self.business(account, cx))
        .child(setting_row(ROOM, cx).child(people_a_day(account, cx)))
        .child(self.paying(account, cx))
        .child(div().mt(px(10.0)).child(table(&account.numbers, cx)))
    }
}
