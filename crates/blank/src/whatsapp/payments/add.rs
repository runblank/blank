//! Adding an account that takes payments.

use blank_protocol::{
    Nothing, call,
    whatsapp::{NewPaymentAccount, PaymentAccount, PaymentAccounts},
};
use blank_ui::{Button, PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::{
    BY_UPI, Refusal,
    rules::accounts::{LONGEST_ACCOUNT, NewAccount, check_account},
};
use gpui::{
    App, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::{COMPANIES, ask_fields::beside, looking::look_again, service_name, sign_in::sign_in};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    frame::first_why,
    parts::{Dialog, FormCell, FormFieldEvent, FormText, Mistakes, Notice, ask},
};

/// What most shops sell, and what nearly all payments are for, as the two codes say it.
const SHOP: &str = "5712";
const ANY_PURPOSE: &str = "00";

/// The fields, by the names that their mistakes have.
const NAME: &str = "name";
const UPI_ID: &str = "upi_id";
const MERCHANT: &str = "merchant_code";
const PURPOSE: &str = "purpose_code";

/// The fields. They need a window, so they are made when it is first drawn.
struct Fields {
    service: Entity<PickList>,
    lines: [(&'static str, Entity<FormText>); 4],
    _heard: [Subscription; 5],
}

/// The window that adds an account.
pub struct AddPayments {
    frame: Frame,
    focus: FocusHandle,
    /// The word of Meta for the payment company, or the one for a UPI ID.
    service: String,
    fields: Option<Fields>,
    mistakes: Mistakes,
    /// The accounts there are.
    accounts: Vec<PaymentAccount>,
    /// What stood in the way when it was added.
    refused: Vec<Refusal>,
    /// It is being added, under this name.
    adding: Option<Task<()>>,
    name: SharedString,
    _reading: Option<Task<()>>,
}

impl AddPayments {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let came = |this: &mut Self, told: PaymentAccounts, cx: &mut Context<Self>| {
            this.accounts = told.accounts;
            this.check(cx);
        };
        let reading = ask::<call::WhatsAppPaymentAccounts, _>(&frame, Nothing {}, cx, came);
        Self {
            frame,
            focus: cx.focus_handle(),
            service: COMPANIES[0].to_string(),
            fields: None,
            mistakes: Mistakes::default(),
            accounts: Vec::new(),
            refused: Vec::new(),
            adding: None,
            name: SharedString::default(),
            _reading: reading,
        }
    }

    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let service = cx.new(|cx| {
            let services = COMPANIES.into_iter().chain([BY_UPI]);
            let services = services.map(|it| PickChoice::new(it, service_name(it).to_string()));
            PickList::new(window, cx)
                .with_no_none()
                .with_choices(services.collect())
                .with_chosen(self.service.clone())
                .with_size(PickListSize::Tall)
        });
        let picked = cx.subscribe(&service, |this, _, event, cx| {
            if let PickListEvent::Picked(Some(service)) = event {
                this.service = service.to_string();
                this.check(cx);
            }
        });
        let lines = [
            (NAME, LONGEST_ACCOUNT, ""),
            (UPI_ID, LONGEST_ACCOUNT, ""),
            (MERCHANT, 4, SHOP),
            (PURPOSE, 2, ANY_PURPOSE),
        ];
        let lines = lines.map(|(at, max, words)| {
            let line = cx.new(|cx| {
                let input = |input: blank_ui::TextInput| input.with_max_length(max);
                let mut line = FormText::with_input(window, cx, input);
                line.set_text(words, cx);
                line
            });
            (at, line)
        });
        let heard = lines.each_ref().map(|(at, line)| {
            let at = *at;
            cx.subscribe(line, move |this, _, event, cx| this.told(at, *event, cx))
        });
        let [name, upi_id, merchant, purpose] = heard;
        self.fields = Some(Fields {
            service,
            lines,
            _heard: [picked, name, upi_id, merchant, purpose],
        });
        self.check(cx);
    }

    fn text<'a>(&self, at: &str, cx: &'a App) -> &'a str {
        let mut lines = self.fields.iter().flat_map(|fields| &fields.lines);
        let line = lines.find(|(name, _)| *name == at);
        line.map_or("", |(_, line)| line.read(cx).text(cx)).trim()
    }

    fn told(&mut self, at: &'static str, event: FormFieldEvent, cx: &mut Context<Self>) {
        match event {
            FormFieldEvent::Changed => {
                self.mistakes.typed(at);
                return self.check(cx);
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(at, !self.text(at, cx).is_empty()),
            FormFieldEvent::Removed | FormFieldEvent::VariableWanted => {}
        }
        // What the server said stays until something changes.
        self.mark(cx);
    }

    /// Looks for mistakes, and marks the fields that have some.
    fn check(&mut self, cx: &mut Context<Self>) {
        self.refused.clear();
        let name = self.text(NAME, cx);
        let mut others = self.accounts.iter();
        let taken = others.any(|other| other.name.to_lowercase() == name.to_lowercase());
        let account = NewAccount {
            name,
            upi_id: (self.service == BY_UPI).then(|| self.text(UPI_ID, cx)),
            merchant_code: self.text(MERCHANT, cx),
            purpose_code: self.text(PURPOSE, cx),
        };
        self.mistakes.set(check_account(&account, taken));
        self.mark(cx);
    }

    /// Marks the fields red that are wrong.
    fn mark(&self, cx: &mut Context<Self>) {
        for (at, line) in self.fields.iter().flat_map(|fields| &fields.lines) {
            let bad = self.mistakes.is_bad(at);
            line.update(cx, |line, cx| line.set_bad(bad, cx));
        }
        cx.notify();
    }

    /// Adds it, and opens the page where somebody signs in to the payment company.
    fn add(&mut self, cx: &mut Context<Self>) {
        let stops = self.mistakes.submit().is_some();
        self.check(cx);
        if stops || self.adding.is_some() {
            return;
        }
        let text = |at| self.text(at, cx).to_string();
        let new = NewPaymentAccount {
            name: text(NAME),
            service: self.service.clone(),
            upi_id: match self.service == BY_UPI {
                true => text(UPI_ID),
                false => String::new(),
            },
            merchant_code: text(MERCHANT),
            purpose_code: text(PURPOSE),
        };
        self.name = new.name.clone().into();
        let frame = self.frame.clone();
        let came = |this: &mut Self, refused: Vec<Refusal>, cx: &mut Context<Self>| {
            this.adding = None;
            if refused.is_empty() {
                // The page with the accounts may be closed by now.
                if let Some(store) = this.frame.store() {
                    look_again(store, cx);
                }
                return this.frame.close_dialog(cx);
            }
            let in_field = |refusal: &Refusal| {
                let at = refusal.at.as_deref();
                at.is_some_and(|at| [NAME, UPI_ID, MERCHANT, PURPOSE].contains(&at))
            };
            let (in_fields, others) = refused.into_iter().partition(in_field);
            this.mistakes.set(in_fields);
            this.refused = others;
            this.mark(cx);
        };
        let adding = sign_in::<call::WhatsAppAddPaymentAccount, _>(&frame, new, cx, came);
        self.adding = Some(adding);
        cx.notify();
    }
}

impl PlaceView for AddPayments {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.adding.is_some().then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        let in_field = || Some(self.mistakes.first()?.why.clone().into());
        first_why(&self.refused).or_else(in_field)
    }

    fn called(&self) -> Option<SharedString> {
        Some(self.name.clone())
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for AddPayments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make_fields(window, cx);
        }
        let by_upi = self.service == BY_UPI;
        let fields = self.fields.as_ref().map(|fields| {
            let [name, upi_id, merchant, purpose] = &fields.lines;
            let cell = |label, (at, line): &(&'static str, Entity<FormText>)| {
                let cell = FormCell::new(label).close().child(line.clone());
                cell.mistakes(self.mistakes.at(at))
            };
            let service = FormCell::new("Paid through").close();
            let codes = [
                cell("Merchant category code", merchant),
                cell("Purpose code", purpose),
            ];
            div()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(service.child(fields.service.clone()))
                .child(cell("Name", name))
                .children(by_upi.then(|| cell("UPI ID", upi_id)))
                .child(beside(codes))
        });
        let refused = self.refused.iter().map(|refusal| refusal.why.clone());
        let form = div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .pt(px(4.0))
            .px(px(20.0))
            .pb(px(20.0))
            .children(refused.map(Notice::new))
            .children(fields);
        let (close, cancel) = (self.frame.clone(), self.frame.clone());
        let add = Button::new("add", if by_upi { "Add" } else { "Continue" });
        let add = add.disabled(self.adding.is_some());
        Dialog::new(Place::AddPayments.title(), &self.focus, move |_, cx| {
            close.close_dialog(cx)
        })
        .small()
        .child(form)
        .footer(div().flex_1())
        .footer(
            Button::new("add-cancel", "Cancel")
                .plain()
                .on_click(move |_, _, cx| cancel.close_dialog(cx)),
        )
        .footer(add.on_click(cx.listener(|this, _, _, cx| this.add(cx))))
    }
}
