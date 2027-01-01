//! The fields of the windows, and the kinds of message with only a few of them.

use blank_whatsapp::rules::message::LONGEST_BODY;
use gpui::{AnyElement, App, Context, Entity, Subscription, Window, div, prelude::*};

use super::say::SayDialog;
use crate::whatsapp::{
    Say,
    parts::{FormArea, FormCell, FormText},
};

/// How high the field for the message is.
const MESSAGE_HEIGHT: f32 = 88.0;

/// One field of a window.
pub struct Field {
    pub shape: Shape,
    _heard: Subscription,
}

/// A field of one line or of several.
pub enum Shape {
    Line(Entity<FormText>),
    Area(Entity<FormArea>),
}

impl Shape {
    pub fn text(&self, cx: &App) -> String {
        match self {
            Self::Line(line) => line.read(cx).text(cx).to_string(),
            Self::Area(area) => area.read(cx).text(cx).to_string(),
        }
    }

    pub fn set_text(&self, text: &str, cx: &mut App) {
        match self {
            Self::Line(line) => line.update(cx, |line, cx| line.set_text(text, cx)),
            Self::Area(area) => area.update(cx, |area, cx| area.set_text(text, cx)),
        }
    }

    pub fn set_bad(&self, bad: bool, cx: &mut App) {
        match self {
            Self::Line(line) => line.update(cx, |line, cx| line.set_bad(bad, cx)),
            Self::Area(area) => area.update(cx, |area, cx| area.set_bad(bad, cx)),
        }
    }

    fn draw(&self) -> AnyElement {
        match self {
            Self::Line(line) => line.clone().into_any_element(),
            Self::Area(area) => area.clone().into_any_element(),
        }
    }
}

impl SayDialog {
    /// The fields of this kind of message, from top to bottom.
    pub(super) fn draw_fields(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let cells = match self.what {
            Say::AskLocation | Say::AskAddress | Say::AskNumber => {
                vec![self.message(LONGEST_BODY, window, cx).into_any_element()]
            }
            _ => Vec::new(),
        };
        let cells = cells.into_iter();
        cells
            .map(|cell| div().flex_none().child(cell).into_any_element())
            .collect()
    }

    fn keep(&mut self, at: &str, shape: Shape, heard: Subscription) {
        let field = Field {
            shape,
            _heard: heard,
        };
        self.fields.insert(at.to_string(), field);
    }

    /// The field for the words of the message.
    pub(super) fn message(
        &mut self,
        max: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        if !self.fields.contains_key("text") {
            let area = cx.new(|cx| FormArea::in_dialog(MESSAGE_HEIGHT, max, window, cx));
            let heard = cx.subscribe(&area, |this, _, event, cx| this.heard("text", *event, cx));
            self.keep("text", Shape::Area(area), heard);
        }
        FormCell::new("Message")
            .close()
            .mistakes(self.mistakes.at("text"))
            .child(self.fields["text"].shape.draw())
    }
}
