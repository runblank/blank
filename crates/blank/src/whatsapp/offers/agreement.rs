//! The agreement that Meta wants before a highest price can be set: who signs it, and whether
//! they did.

use std::time::Duration;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Agreement, Offers, Part, Signer, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{Refusal, rules::offers::check_signer, stops};
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Render, SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use crate::cloud_file::now_secs;
use crate::whatsapp::{
    Frame, PlaceView,
    frame::first_why,
    parts::{Dialog, FormCell, FormFieldEvent, FormText, Mistakes, Notice, NoticeSign, When, ask},
    write::send::did_not_work,
};

/// The fields by the names their mistakes go by.
const NAME: &str = "name";
const EMAIL: &str = "email";

/// How long a name and an address can be at Meta.
const LONGEST_NAME: usize = 100;
const LONGEST_EMAIL: usize = 128;

const WHY: &str = "Meta needs a signed agreement before you can set a price. You only sign once.";

/// Somebody signed the agreement.
pub struct Signed;

/// The dialog in which somebody is asked to sign.
pub struct PriceAgreement {
    frame: Frame,
    focus: FocusHandle,
    /// It closes by itself once somebody signed. Otherwise the price follows.
    alone: bool,
    /// How it stands, once it was read.
    stands: Option<Agreement>,
    /// Who signs, made when the window first draws them.
    fields: Option<([Entity<FormText>; 2], [Subscription; 2])>,
    mistakes: Mistakes,
    /// What was refused, until something changes.
    refused: Vec<Refusal>,
    reading: Option<Task<()>>,
    /// Meta is asked to send it, or whether somebody signed.
    asking: Option<Task<()>>,
    /// Waits until Meta sends it again.
    _waiting: Option<Task<()>>,
}

impl EventEmitter<Signed> for PriceAgreement {}

impl PriceAgreement {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            alone: true,
            stands: None,
            fields: None,
            mistakes: Mistakes::default(),
            refused: Vec::new(),
            reading: None,
            asking: None,
            _waiting: None,
        };
        this.read(cx);
        this
    }

    /// Stays open once somebody signed, for the dialog of the price it stands in.
    pub fn before_price(mut self) -> Self {
        self.alone = false;
        self
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let take = |this: &mut Self, offers: Offers, cx: &mut Context<Self>| {
            this.take(offers.agreement, cx);
        };
        self.reading = ask::<call::WhatsAppOffers, _>(&self.frame, Nothing {}, cx, take);
    }

    fn take(&mut self, stands: Agreement, cx: &mut Context<Self>) {
        if matches!(stands, Agreement::Signed { .. }) {
            cx.emit(Signed);
            if self.alone {
                self.frame.close_dialog(cx);
            }
        }
        if let Agreement::Waiting { again_at, .. } = &stands {
            let left = again_at - now_secs() as i64;
            let left = Duration::from_secs(left.try_into().unwrap_or_default());
            self._waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
        self.stands = Some(stands);
        cx.notify();
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut heard = |name: &'static str, max: usize| {
            let field =
                cx.new(|cx| FormText::with_input(window, cx, |input| input.with_max_length(max)));
            let heard = cx.subscribe(&field, move |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(name, filled, *event, cx);
            });
            (field, heard)
        };
        let (name, hears_name) = heard(NAME, LONGEST_NAME);
        let (email, hears_email) = heard(EMAIL, LONGEST_EMAIL);
        window.focus(&name.focus_handle(cx), cx);
        self.fields = Some(([name, email], [hears_name, hears_email]));
    }

    fn signer(&self, cx: &App) -> Option<Signer> {
        let (fields, _) = self.fields.as_ref()?;
        let [name, email] = fields
            .each_ref()
            .map(|field| field.read(cx).text(cx).trim().to_string());
        Some(Signer { name, email })
    }

    fn touched(&mut self, name: &str, filled: bool, event: FormFieldEvent, cx: &mut Context<Self>) {
        match event {
            FormFieldEvent::Changed => {
                self.mistakes.typed(name);
                self.refused.clear();
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(name, filled),
            FormFieldEvent::VariableWanted | FormFieldEvent::Removed => {}
        }
        self.check(cx);
    }

    /// Finds again what is wrong, and marks the fields.
    fn check(&mut self, cx: &mut Context<Self>) {
        let Some(signer) = self.signer(cx) else {
            return;
        };
        let mut wrong = check_signer(&signer.name, &signer.email);
        wrong.extend(self.refused.iter().filter(|one| has_field(one)).cloned());
        self.mistakes.set(wrong);
        self.mark(cx);
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            for (field, name) in fields.iter().zip([NAME, EMAIL]) {
                let bad = self.mistakes.is_bad(name);
                field.update(cx, |field, cx| field.set_bad(bad, cx));
            }
        }
        cx.notify();
    }
}

/// What the buttons do.
impl PriceAgreement {
    fn send_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refused.clear();
        self.check(cx);
        if let Some(first) = self.mistakes.submit().map(|first| first.at.clone()) {
            if let Some(([name, email], _)) = &self.fields {
                let field = if first.as_deref() == Some(EMAIL) {
                    email
                } else {
                    name
                };
                window.focus(&field.focus_handle(cx), cx);
            }
            return self.mark(cx);
        }
        if let Some(signer) = self.signer(cx) {
            self.send(signer, cx);
        }
    }

    /// Has Meta send the agreement.
    fn send(&mut self, signer: Signer, cx: &mut Context<Self>) {
        let store = self.frame.store().map(|store| store.read(cx));
        let asked =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppSendAgreement>(signer, cx));
        let Some(asked) = asked else {
            return;
        };
        self.asking = Some(cx.spawn(async move |this, cx| {
            let said = asked.await.ok();
            this.update(cx, |this, cx| {
                this.asking = None;
                this.refused = match said {
                    Some(said) if stops(&said.refused) => said.refused,
                    Some(_) => Vec::new(),
                    None => vec![did_not_work()],
                };
                if this.refused.is_empty() {
                    this.read(cx);
                }
                this.check(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Asks Meta whether somebody has signed.
    fn look(&mut self, cx: &mut Context<Self>) {
        let store = self.frame.store().map(|store| store.read(cx));
        let asked =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppOffersLook>(Nothing {}, cx));
        let Some(asked) = asked else {
            return;
        };
        self.refused.clear();
        self.asking = Some(cx.spawn(async move |this, cx| {
            let said = asked.await;
            this.update(cx, |this, cx| {
                this.asking = None;
                match said {
                    Ok(offers) => this.take(offers.agreement, cx),
                    Err(_) => this.refused = vec![did_not_work()],
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

/// Whether what was refused belongs to one of the fields.
fn has_field(refused: &Refusal) -> bool {
    matches!(refused.at.as_deref(), Some(NAME | EMAIL))
}

impl PriceAgreement {
    /// The fields for somebody who signs, and the buttons under them.
    fn first(&self, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let fields = self.fields.as_ref().map(|(fields, _)| {
            let labels = [("Name of the person who signs", NAME), ("Email", EMAIL)];
            let cells = fields.iter().zip(labels);
            cells.map(|(field, (label, name))| {
                let cell = FormCell::new(label)
                    .close()
                    .mistakes(self.mistakes.at(name));
                cell.child(field.clone()).into_any_element()
            })
        });
        let why = div().mb(px(2.0)).child(Notice::new(WHY).narrow());
        let body = [why.into_any_element()];
        let body = body.into_iter().chain(fields.into_iter().flatten());
        let frame = self.frame.clone();
        let cancel = Button::new("agreement-cancel", "Cancel")
            .plain()
            .on_click(move |_, _, cx| frame.close_dialog(cx));
        let send = Button::new("agreement-send", "Send agreement")
            .working(self.asking.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.send_first(window, cx)));
        let buttons = vec![
            div().flex_1().into_any_element(),
            cancel.into_any_element(),
            send.into_any_element(),
        ];
        (body.collect(), buttons)
    }

    /// Who has to sign it, and when Meta sends it again.
    fn waiting(
        &self,
        signer: Signer,
        sent_at: i64,
        again_at: i64,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let sent = When::at(sent_at).full_date_and_time();
        let words = format!(
            "Meta sent the agreement to {} on {sent}. {} has to open the link in that email and \
             accept it.",
            signer.email, signer.name
        );
        let notice = Notice::new(words).sign(NoticeSign::Clock).narrow();
        let busy = self.asking.is_some();
        let early = again_at > now_secs() as i64;
        let when = early.then(|| {
            let when = When::at(again_at).time();
            format!("You can send it again at {when}.")
        });
        let when = div()
            .flex_1()
            .min_w_0()
            .text_color(cx.theme().colors.soft)
            .children(when);
        let again = Button::new("agreement-again", "Send again")
            .plain()
            .disabled(early || busy)
            .on_click(cx.listener(move |this, _, _, cx| this.send(signer.clone(), cx)));
        let check = Button::new("agreement-check", "Check again")
            .working(busy)
            .on_click(cx.listener(|this, _, _, cx| this.look(cx)));
        let buttons = vec![
            when.into_any_element(),
            again.into_any_element(),
            check.into_any_element(),
        ];
        (vec![notice.into_any_element()], buttons)
    }

    /// What was refused and belongs to no field.
    fn refused(&self, cx: &App) -> Option<Div> {
        let refused = self.refused.iter().find(|one| !has_field(one))?;
        let why = SharedString::from(refused.why.clone());
        Some(div().text_color(cx.theme().colors.bad).child(why))
    }
}

impl PlaceView for PriceAgreement {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Offers) {
            self.read(cx);
        }
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let fields = self.fields.as_ref();
        let name = fields.map(|([name, _], _)| name.focus_handle(cx));
        Some(name.unwrap_or_else(|| self.focus.clone()))
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.asking.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for PriceAgreement {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stands == Some(Agreement::None) && self.fields.is_none() {
            self.make(window, cx);
        }
        let (body, buttons) = match self.stands.clone() {
            Some(Agreement::None) => self.first(cx),
            Some(Agreement::Waiting {
                name,
                email,
                sent_at,
                again_at,
            }) => self.waiting(Signer { name, email }, sent_at, again_at, cx),
            Some(Agreement::Signed { .. }) | None => (Vec::new(), Vec::new()),
        };
        let frame = self.frame.clone();
        let dialog = Dialog::new("Highest price", &self.focus, move |_, cx| {
            frame.close_dialog(cx);
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .pt(px(4.0))
            .px(px(20.0))
            .pb(px(20.0))
            .children(body)
            .children(self.refused(cx));
        let dialog = dialog.small().lift(0.0).child(body);
        buttons.into_iter().fold(dialog, Dialog::footer)
    }
}
