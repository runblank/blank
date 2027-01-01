//! Giving money back: how much and how fast.

use blank_theme::ActiveTheme;
use blank_ui::{Button, PickChoice, Segmented, SegmentedEvent, TextInputEvent, TextStyles};
use blank_whatsapp::{Money, RefundSpeed, Refusal, rules::selling::wrong_refund};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    MouseDownEvent, Pixels, Point, Render, SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::whatsapp::parts::{
    FormCell, FormFieldEvent, FormText,
    amount::{in_field, sign, units},
    popup_frame,
};

/// How much fits into the field.
const LONGEST_AMOUNT: usize = 12;

/// How fast the money goes back, by the word for it.
const SPEEDS: [(&str, RefundSpeed); 2] = [
    ("Normal", RefundSpeed::Normal),
    ("Instant", RefundSpeed::Instant),
];

/// What came of the question.
pub enum RefundEvent {
    /// Give this much back, in the whole unit of the currency.
    Refund(f64, RefundSpeed),
    /// It was left with a press at this place.
    Left(Point<Pixels>),
}

/// The question how much of a payment goes back.
pub struct RefundAsked {
    paid: Money,
    /// What of it can still go back.
    left: Money,
    amount: Entity<FormText>,
    speed: Entity<Segmented>,
    chosen: RefundSpeed,
    /// It is being given back.
    waits: bool,
    /// Why it wasn't given back.
    refused: Option<SharedString>,
    _heard: [Subscription; 3],
}

impl EventEmitter<RefundEvent> for RefundAsked {}

impl RefundAsked {
    pub fn new(paid: Money, left: Money, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let amount = cx.new(|cx| {
            let field =
                FormText::with_input(window, cx, |input| input.with_max_length(LONGEST_AMOUNT));
            let mut field = field.starts_with(sign(&paid.currency));
            field.set_text(&in_field(&left), cx);
            field
        });
        let speed = cx.new(|cx| {
            let choices = SPEEDS.map(|(word, _)| PickChoice::new(word, word));
            let speed = Segmented::new(cx).like_field().full().tall();
            speed.with_choices(choices.into()).with_chosen(SPEEDS[0].0)
        });
        let input = amount.read(cx).input().clone();
        let heard = [
            cx.subscribe(&input, |this, _, event, cx| {
                if matches!(event, TextInputEvent::Submitted(_)) {
                    this.refund(cx);
                }
            }),
            cx.subscribe(&amount, |this, _, event, cx| {
                if *event == FormFieldEvent::Changed {
                    this.refused = None;
                    this.look(cx);
                }
            }),
            cx.subscribe(&speed, |this, _, event, cx| {
                let SegmentedEvent::Picked(word) = event;
                let picked = SPEEDS.iter().find(|(speed, _)| *speed == word.as_ref());
                this.chosen = picked.map(|(_, speed)| *speed).unwrap_or_default();
                cx.notify();
            }),
        ];
        Self {
            paid,
            left,
            amount,
            speed,
            chosen: RefundSpeed::default(),
            waits: false,
            refused: None,
            _heard: heard,
        }
    }

    /// What is typed as an amount.
    fn typed(&self, cx: &Context<Self>) -> Option<Money> {
        Money::read(self.amount.read(cx).text(cx), &self.paid.currency)
    }

    /// What is wrong with it. Nothing is while it is being given back.
    fn wrong(&self, cx: &Context<Self>) -> Option<Refusal> {
        let typed = self.typed(cx).map_or(0.0, |typed| units(&typed));
        let wrong = || wrong_refund(typed, &self.paid, &self.left);
        (!self.waits).then(wrong).flatten()
    }

    /// Marks the field when what is typed there is wrong.
    fn look(&mut self, cx: &mut Context<Self>) {
        let bad = self.wrong(cx).is_some();
        self.amount.update(cx, |field, cx| field.set_bad(bad, cx));
        cx.notify();
    }

    /// Takes how much can still go back, now that somebody else gave back a part.
    pub(super) fn set_left(&mut self, left: Money, cx: &mut Context<Self>) {
        self.left = left;
        self.look(cx);
    }

    fn refund(&mut self, cx: &mut Context<Self>) {
        if !self.waits
            && self.wrong(cx).is_none()
            && let Some(typed) = self.typed(cx)
        {
            self.waits = true;
            self.refused = None;
            cx.emit(RefundEvent::Refund(units(&typed), self.chosen));
            cx.notify();
        }
    }

    /// Says why nothing was given back. Somebody can try again.
    pub(super) fn refuse(&mut self, why: SharedString, cx: &mut Context<Self>) {
        self.waits = false;
        self.refused = Some(why);
        self.look(cx);
    }
}

impl Focusable for RefundAsked {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.amount.focus_handle(cx)
    }
}

impl Render for RefundAsked {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wrong = self.wrong(cx);
        let words = match (&wrong, self.typed(cx)) {
            (None, Some(typed)) => format!("Refund {typed}"),
            _ => "Refund".to_string(),
        };
        let stops = wrong.is_some() || self.waits;
        let why = wrong.map(|wrong| wrong.why.into());
        let why = why.or_else(|| self.refused.clone()).map(|why| {
            let why = div().mb(px(8.0)).text_meta().child(why);
            why.text_color(cx.theme().colors.bad)
        });
        let refund = Button::new("refund", words)
            .full()
            .disabled(stops)
            .on_click(cx.listener(|this, _, _, cx| this.refund(cx)));
        popup_frame(cx)
            .id("refund-asked")
            .w(px(262.0))
            .pt(px(12.0))
            .px(px(14.0))
            .pb(px(14.0))
            .child(FormCell::new("Amount").close().child(self.amount.clone()))
            .child(div().my(px(9.0)).child(self.speed.clone()))
            .children(why)
            .child(refund)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" {
                    this.refund(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|_, event: &MouseDownEvent, _, cx| {
                cx.emit(RefundEvent::Left(event.position));
            }))
    }
}
