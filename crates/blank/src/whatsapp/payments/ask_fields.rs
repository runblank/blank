//! The fields of the window that asks for a payment.

use blank_whatsapp::rules::{
    message::{LONGEST_BODY, LONGEST_FOOTER},
    selling::LONGEST_ORDER,
};
use gpui::{AnyElement, Context, Window, prelude::*};

use super::ask::AskForPayment;
use crate::whatsapp::{
    parts::{FormArea, FormCell, FormText},
    write::fields::{MESSAGE_HEIGHT, Shape},
};

/// The field with the message.
pub(super) const TEXT: &str = "text";

/// How a field of one line is made.
#[derive(Clone, Copy)]
enum Look {
    /// Counts its characters against the most it holds.
    Counted(usize),
}

impl Look {
    fn make(self, window: &mut Window, cx: &mut Context<FormText>) -> FormText {
        match self {
            Self::Counted(max) => FormText::counted(max, window, cx).in_dialog(),
        }
    }
}

impl AskForPayment {
    /// The field for the words known as `at`, made when it is first shown.
    fn line(
        &mut self,
        at: &str,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.fields.contains_key(at) {
            let words = self.asked.words(at).cloned().unwrap_or_default();
            let line = cx.new(|cx| {
                let mut line = look.make(window, cx);
                line.set_text(&words, cx);
                line
            });
            let name = at.to_string();
            let heard = cx.subscribe(&line, move |this, _, event, cx| {
                this.told(&name, *event, cx);
            });
            self.fields
                .insert(at.to_string(), (Shape::Line(line), heard));
        }
        self.fields[at].0.draw()
    }

    /// A field of one line with its label and what is wrong with it.
    fn cell(
        &mut self,
        label: &'static str,
        at: &str,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let line = self.line(at, look, window, cx);
        let mistakes = self.mistakes.at(at);
        FormCell::new(label).close().mistakes(mistakes).child(line)
    }

    fn message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        if !self.fields.contains_key(TEXT) {
            let words = self.asked.text.clone();
            let area = cx.new(|cx| {
                let mut area = FormArea::in_dialog(MESSAGE_HEIGHT, LONGEST_BODY, window, cx);
                area.set_text(&words, cx);
                area
            });
            let heard = cx.subscribe(&area, |this, _, event, cx| this.told(TEXT, *event, cx));
            let field = (Shape::Area(area), heard);
            self.fields.insert(TEXT.to_string(), field);
        }
        let area = self.fields[TEXT].0.draw();
        FormCell::new("Message").close().child(area)
    }

    /// All fields, from top to bottom.
    pub(super) fn form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let order = self.cell(
            "Order number",
            "order",
            Look::Counted(LONGEST_ORDER),
            window,
            cx,
        );
        let mut rows = vec![
            order.into_any_element(),
            self.message(window, cx).into_any_element(),
        ];
        let footer = self.cell(
            "Footer",
            "footer",
            Look::Counted(LONGEST_FOOTER),
            window,
            cx,
        );
        rows.push(footer.optional().into_any_element());
        rows
    }
}
