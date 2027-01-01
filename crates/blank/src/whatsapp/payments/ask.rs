//! Asking for a payment in a chat: the window with the order, and the phone beside it.

use std::collections::{BTreeMap, BTreeSet};

use blank_core::ListQuery;
use blank_protocol::{
    Nothing, call,
    whatsapp::{
        Line, ListOf, Listed, Message, MessagePage, MessagesOf, Part, PaymentAccount,
        PaymentAccounts, PaymentLine, Place as Lines, ProductLine, WhatsAppNews,
    },
};
use blank_ui::{Button, PickChoice, whatsapp::Said};
use blank_whatsapp::{BY_UPI, Content, DeliverTo, OrderItem, payment_company};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, IntoElement, Render,
    SharedString, Subscription, Task, Window, prelude::*,
};

use super::{
    ask_fields::{Picks, THROUGH},
    asked::{Asked, Item, address_in, is_right, number_after},
    order::of_order,
    outgoing::{AboutOrder, Outgoing},
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    catalog::{
        picker::{Many, ProductPicker, ProductsChosen},
        picture::{pictures_here, product_files},
        read_products::read_products,
    },
    chats::Files,
    parts::{FormFieldEvent, Mistakes, Notice, ask, phone, when::unix_now},
    persons_step::open_from_settings,
    write::{fields::Shape, say::Sent},
};

/// How wide the window is.
const WIDTH: f32 = 860.0;

/// How large the largest picture of a product is here.
const PICTURE: f32 = 48.0;

/// How many orders are looked through for the number that comes next.
const LATEST_ORDERS: u64 = 50;

/// How many messages are looked through for the order and the address.
const MESSAGES: u64 = 50;

/// What is being read for the window.
#[derive(Default)]
struct Reading {
    accounts: Option<Task<()>>,
    numbers: Option<Task<()>>,
    number: Option<Task<()>>,
    chat: Option<Task<()>>,
    products: Option<Task<()>>,
}

/// The window that asks one person for a payment.
pub struct AskForPayment {
    out: Outgoing,
    /// The id of the message with the order that this answers.
    ordered: Option<String>,
    pub(super) asked: Asked,
    pub(super) mistakes: Mistakes,
    /// The fields that were shown so far, by the name of what stands in them.
    pub(super) fields: BTreeMap<String, (Shape, Subscription)>,
    /// They need a window, so they are made when it is first drawn.
    pub(super) picks: Option<Picks>,
    pub(super) picker: Option<(Entity<ProductPicker>, Subscription)>,
    pub(super) pictures: Entity<Files>,
    /// The accounts that take payments. Missing until they are read.
    accounts: Option<Vec<PaymentAccount>>,
    /// The payment company that wants a test payment before the first real one.
    wants_test: Option<String>,
    /// The order numbers of which it is known that they are taken.
    taken: BTreeSet<String>,
    reading: Reading,
    _pictures: Subscription,
}

impl EventEmitter<Sent> for AskForPayment {}

impl AskForPayment {
    /// The window for the chat with this id, or for the person with this phone number.
    /// `ordered` is the id of the message with the order that is to be paid.
    pub fn new(
        chat: String,
        ordered: Option<String>,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        let pictures = product_files(&frame, PICTURE, PICTURE, cx);
        let drawn = cx.observe(&pictures, |_, _, cx| cx.notify());
        let mut this = Self {
            out: Outgoing::new(frame, cx.focus_handle()),
            asked: Asked::new(ordered.is_some()),
            ordered,
            mistakes: Mistakes::default(),
            fields: BTreeMap::new(),
            picks: None,
            picker: None,
            pictures,
            accounts: None,
            wants_test: None,
            taken: BTreeSet::new(),
            reading: Reading::default(),
            _pictures: drawn,
        };
        // What is too much for the account comes from the amounts, not from this field.
        this.mistakes.reached(THROUGH);
        this.read_accounts(cx);
        this.read_numbers(cx);
        this.write_to(chat, cx);
        this
    }

    fn read_accounts(&mut self, cx: &mut Context<Self>) {
        let came = |this: &mut Self, told: PaymentAccounts, cx: &mut Context<Self>| {
            let mut all = told.accounts.iter();
            let wants_test = all.find(|account| account.needs_testing);
            let company = wants_test.map(|account| payment_company(&account.service));
            this.wants_test = company.map(str::to_string);
            let active = told.accounts.into_iter().filter(|account| account.active);
            this.accounts = Some(active.collect());
            this.show_accounts(cx);
        };
        let frame = &self.out.frame;
        self.reading.accounts =
            ask::<call::WhatsAppPaymentAccounts, _>(frame, Nothing {}, cx, came);
    }

    /// Lets somebody choose among the accounts there are. The first one is chosen at first.
    pub(super) fn show_accounts(&mut self, cx: &mut Context<Self>) {
        let Some(accounts) = &self.accounts else {
            return;
        };
        let names = accounts.iter().map(|account| account.name.clone());
        let names: Vec<String> = names.collect();
        if !names.contains(&self.asked.through) {
            self.asked.through = names.first().cloned().unwrap_or_default();
        }
        if let Some(picks) = &self.picks {
            let choices = names
                .into_iter()
                .map(|name| PickChoice::new(name.clone(), name));
            let chosen = Some(self.asked.through.clone()).filter(|name| !name.is_empty());
            picks.through.update(cx, |list, cx| {
                list.set_choices(choices.collect(), cx);
                list.set_chosen(chosen.map(SharedString::from), cx);
            });
        }
        self.changed(cx);
    }

    /// Finds the number that the next order gets.
    fn read_numbers(&mut self, cx: &mut Context<Self>) {
        let asked = ListOf {
            find: ListQuery::default(),
            from: 0,
            count: LATEST_ORDERS,
        };
        let came = |this: &mut Self, found: Listed<PaymentLine>, cx: &mut Context<Self>| {
            let used: Vec<String> = found.rows.into_iter().map(|line| line.order).collect();
            if this.asked.order.is_empty()
                && let Some(next) = number_after(&used)
            {
                this.asked.order = next;
            }
            this.taken.extend(used);
            this.fill_again(cx);
        };
        let frame = &self.out.frame;
        self.reading.numbers = ask::<call::WhatsAppPayments, _>(frame, asked, cx, came);
    }

    /// Finds out whether there was an order with the number that stands in the field.
    fn read_number(&mut self, cx: &mut Context<Self>) {
        let asked = of_order(self.asked.order.trim());
        let came = |this: &mut Self, found: Listed<PaymentLine>, cx: &mut Context<Self>| {
            this.taken
                .extend(found.rows.into_iter().map(|line| line.order));
            this.changed(cx);
        };
        let frame = &self.out.frame;
        self.reading.number = ask::<call::WhatsAppPayments, _>(frame, asked, cx, came);
    }

    /// Takes the order that is answered and the address, when they are in these messages.
    fn take_messages(&mut self, page: MessagePage, cx: &mut Context<Self>) {
        let messages = page.lines.iter().filter_map(|line| match line {
            Line::Message(message) => Some(&**message),
            Line::Call(_) => None,
        });
        let messages: Vec<&Message> = messages.collect();
        let mut newest_first = messages.iter().rev();
        if let Some(found) = newest_first.find_map(|message| delivered_to(&message.content)) {
            let to = &mut self.asked.deliver_to;
            let name = std::mem::take(&mut to.name);
            *to = found;
            if to.name.is_empty() {
                to.name = name;
            }
        }
        let ordered = messages
            .iter()
            .find(|it| Some(&it.id) == self.ordered.as_ref());
        if let Some(Content::Order(order)) = ordered.map(|message| &message.content) {
            self.read_order(order.items.clone(), cx);
        }
        self.fill_again(cx);
    }

    /// Takes what was ordered, as the catalog has it now.
    fn read_order(&mut self, ordered: Vec<OrderItem>, cx: &mut Context<Self>) {
        let codes = ordered.iter().filter_map(|item| item.code.clone());
        let codes: Vec<String> = codes.collect();
        let came = move |this: &mut Self, now: Vec<ProductLine>, cx: &mut Context<Self>| {
            this.asked.take_order(&ordered, &now);
            this.fill_again(cx);
        };
        let frame = &self.out.frame;
        self.reading.products = read_products(frame, codes, cx, came);
    }

    /// Something in the order changed.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.out.changed();
        let accounts = self.accounts.iter().flatten();
        let mut chosen = accounts.filter(|account| account.name == self.asked.through);
        let to_upi = chosen.any(|account| account.service == BY_UPI);
        let used = self.taken.contains(self.asked.order.trim());
        self.mistakes.set(self.asked.mistakes(used, to_upi));
        self.mark(cx);
        cx.notify();
    }

    /// Marks the fields red that are wrong.
    fn mark(&self, cx: &mut Context<Self>) {
        for (at, (shape, _)) in &self.fields {
            let bad = self.mistakes.is_bad(mistakes_of(at));
            let bad = bad && !is_right(at, &shape.text(cx));
            shape.set_bad(bad, cx);
        }
        if let Some(picks) = &self.picks {
            let bad = self.mistakes.is_bad(THROUGH);
            picks.through.update(cx, |list, cx| list.set_bad(bad, cx));
        }
    }

    /// Takes what a field tells.
    pub(super) fn told(&mut self, at: &str, event: FormFieldEvent, cx: &mut Context<Self>) {
        let Some(text) = self.fields.get(at).map(|(shape, _)| shape.text(cx)) else {
            return;
        };
        match event {
            FormFieldEvent::Changed => {
                if let Some(words) = self.asked.words(at)
                    && *words != text
                {
                    *words = text;
                    self.mistakes.typed(mistakes_of(at));
                    if at == "order" {
                        self.read_number(cx);
                    }
                    self.changed(cx);
                }
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => {
                let filled = !text.trim().is_empty();
                self.mistakes.left(mistakes_of(at), filled);
            }
            FormFieldEvent::Removed | FormFieldEvent::VariableWanted => {}
        }
        self.mark(cx);
        cx.notify();
    }

    /// Writes the order into its fields again after it changed in another way than by typing,
    /// and forgets the fields of what is no longer in it.
    fn fill_again(&mut self, cx: &mut Context<Self>) {
        let asked = &mut self.asked;
        self.fields.retain(|at, (shape, _)| {
            let fixed = asked.is_fixed(at);
            let words = asked.words(at);
            if let Some(words) = &words {
                shape.set_text(words, cx);
                shape.set_disabled(fixed, cx);
            }
            words.is_some()
        });
        self.changed(cx);
    }

    /// Opens the catalog under the button, which is `under` high, or closes it.
    pub(super) fn choose_products(
        &mut self,
        under: f32,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (picker, _) = self.picker.get_or_insert_with(|| {
            let (frame, files) = (self.out.frame.clone(), self.pictures.clone());
            let picker = cx.new(|cx| ProductPicker::new(frame, files, under, window, cx));
            let heard = cx.subscribe(&picker, |this, _, event: &ProductsChosen, cx| {
                this.asked.choose(&event.0);
                this.read_stock(cx);
                this.fill_again(cx);
            });
            (picker, heard)
        });
        let chosen = self.asked.products().cloned().collect();
        let many = Many {
            least: 1,
            most: None,
        };
        picker.update(cx, |picker, cx| {
            picker.toggle(chosen, Some(many), click, window, cx);
        });
        cx.notify();
    }

    /// Finds out how many there are of the products in the order.
    fn read_stock(&mut self, cx: &mut Context<Self>) {
        let codes = self.asked.products().map(|product| product.code.clone());
        let codes = codes.collect();
        let came = |this: &mut Self, now: Vec<ProductLine>, cx: &mut Context<Self>| {
            this.asked.take_stock(&now);
            this.changed(cx);
        };
        let frame = &self.out.frame;
        self.reading.products = read_products(frame, codes, cx, came);
    }

    pub(super) fn add_item(&mut self, cx: &mut Context<Self>) {
        self.asked.items.push(Item::other());
        self.changed(cx);
    }

    pub(super) fn remove_item(&mut self, place: usize, cx: &mut Context<Self>) {
        if self.asked.items.len() > 1 {
            self.asked.items.remove(place);
            self.mistakes.forget("items.");
            self.fill_again(cx);
        }
    }

    fn is_ready(&self) -> bool {
        let whole = !self.asked.lacks_something();
        whole && self.mistakes.first().is_none()
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let Some(to) = self.out.to.as_ref().filter(|_| self.is_ready()) else {
            return;
        };
        let asked = self.asked.filled(&to.chat.id);
        self.send_with::<blank_whatsapp::AskForPayment>(&asked, cx);
    }

    /// Says that nobody can pay yet, once that is known.
    fn not_connected(&self) -> Option<Notice> {
        let none = self.accounts.as_ref().is_some_and(Vec::is_empty);
        none.then(|| {
            if let Some(company) = &self.wants_test {
                return Notice::new(format!(
                    "{company} wants a test payment first. Make one in Settings."
                ));
            }
            let frame = self.out.frame.clone();
            let connect = Button::new("connect-payments", "Connect one");
            let connect = connect.on_click(move |_, _, cx| {
                frame.close_dialog(cx);
                open_from_settings(Place::Payments, &frame, cx);
            });
            Notice::new("You haven't connected a way to take payments yet.").button(connect)
        })
    }
}

/// The name that the mistakes of the field `at` have: how many and what one costs share the one
/// of their row.
fn mistakes_of(at: &str) -> &str {
    let row = at.strip_suffix(".quantity");
    row.or_else(|| at.strip_suffix(".price")).unwrap_or(at)
}

/// Where somebody said that things go, when this is such a message.
fn delivered_to(content: &Content) -> Option<DeliverTo> {
    match content {
        Content::Payment(payment) => payment.deliver_to.clone(),
        Content::Address { lines } => Some(address_in(lines)),
        _ => None,
    }
}

impl AboutOrder for AskForPayment {
    fn out(&mut self) -> &mut Outgoing {
        &mut self.out
    }

    fn met(&mut self, cx: &mut Context<Self>) {
        let Some(to) = &self.out.to else {
            return;
        };
        self.asked.deliver_to.name = to.chat.person.clone();
        let place = self.ordered.clone().map_or(Lines::End, Lines::Around);
        let asked = MessagesOf {
            chat: to.chat.id.clone(),
            place,
            count: MESSAGES,
        };
        let frame = &self.out.frame;
        self.reading.chat = ask::<call::WhatsAppMessages, _>(frame, asked, cx, Self::take_messages);
        self.fill_again(cx);
    }
}

impl PlaceView for AskForPayment {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.out.focus.clone())
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Payments) {
            self.read_accounts(cx);
            self.read_number(cx);
        }
        self.chats_changed(news, cx);
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.out.waits()
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.out.why()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for AskForPayment {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.picks.is_none() {
            self.make_picks(window, cx);
        }
        let notice = self.not_connected().map(IntoElement::into_any_element);
        let mut form: Vec<AnyElement> = notice.into_iter().collect();
        form.extend(self.form(window, cx));
        let pictures = pictures_here(&self.pictures, self.asked.products(), cx);
        let says = Said::from(Content::Payment(Box::new(self.asked.payment(unix_now()))));
        let phone = phone("payment-phone", self.out.business())
            .pictures(move |file| {
                let mut pictures = pictures.iter();
                let found = pictures.find(|(other, _)| other == file);
                found.map(|(_, picture)| picture.clone())
            })
            .says([says]);
        let send = self.out.send_button(self.is_ready());
        let send = send.on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        let title = "Ask for a payment";
        self.out.window(title, WIDTH, form, phone, send, cx)
    }
}
