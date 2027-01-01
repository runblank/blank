//! Giving money back.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::{Money, Refusal, rules::selling::wrong_refund};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    MouseDownEvent, Pixels, Point, Render, Subscription, Window, div, prelude::*, px,
};

use crate::whatsapp::parts::{
    FormCell, FormFieldEvent, FormText,
    amount::{in_field, sign, units},
    popup_frame,
};

/// How much fits into the field.
const LONGEST_AMOUNT: usize = 12;

/// What came of the question.
pub enum RefundEvent {
    /// Give this much back, in the whole unit of the currency.
    Refund(f64),
    /// It was left with a press at this place.
    Left(Point<Pixels>),
}

/// The question how much of a payment goes back.
pub struct RefundAsked {
    paid: Money,
    amount: Entity<FormText>,
    _heard: Subscription,
}

impl EventEmitter<RefundEvent> for RefundAsked {}

impl RefundAsked {
    pub fn new(paid: Money, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let amount = cx.new(|cx| {
            let field =
                FormText::with_input(window, cx, |input| input.with_max_length(LONGEST_AMOUNT));
            let mut field = field.starts_with(sign(&paid.currency));
            field.set_text(&in_field(&paid), cx);
            field
        });
        let heard = cx.subscribe(&amount, |this, _, event, cx| {
            if *event == FormFieldEvent::Changed {
                let bad = this.wrong(cx).is_some();
                this.amount.update(cx, |field, cx| field.set_bad(bad, cx));
                cx.notify();
            }
        });
        Self {
            paid,
            amount,
            _heard: heard,
        }
    }

    /// What is typed as an amount.
    fn typed(&self, cx: &Context<Self>) -> Option<Money> {
        Money::read(self.amount.read(cx).text(cx), &self.paid.currency)
    }

    fn wrong(&self, cx: &Context<Self>) -> Option<Refusal> {
        let typed = self.typed(cx).map_or(0.0, |typed| units(&typed));
        wrong_refund(typed, &self.paid)
    }

    fn refund(&mut self, cx: &mut Context<Self>) {
        if self.wrong(cx).is_none()
            && let Some(typed) = self.typed(cx)
        {
            cx.emit(RefundEvent::Refund(units(&typed)));
        }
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
        let why = wrong.as_ref().map(|wrong| {
            let why = div().mb(px(8.0)).text_meta().child(wrong.why.clone());
            why.text_color(cx.theme().colors.bad)
        });
        let refund = Button::new("refund", words)
            .full()
            .disabled(wrong.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.refund(cx)));
        popup_frame(cx)
            .id("refund-asked")
            .w(px(262.0))
            .pt(px(12.0))
            .px(px(14.0))
            .pb(px(14.0))
            .child(FormCell::new("Amount").close().child(self.amount.clone()))
            .child(div().h(px(9.0)))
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
