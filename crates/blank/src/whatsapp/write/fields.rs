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

/// How a field of one line is made.
#[derive(Clone, Copy, Default)]
pub struct LineLook {
    /// The most characters, when they are counted.
    pub max: Option<usize>,
    pub placeholder: &'static str,
    /// Counts only while somebody types in it.
    pub quiet: bool,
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
            Say::Location => self.location(window, cx),
            _ => Vec::new(),
        };
        let cells = cells.into_iter();
        cells
            .map(|cell| div().flex_none().child(cell).into_any_element())
            .collect()
    }

    /// A field of one line for the words known as `at`, without its label.
    pub(super) fn line(
        &mut self,
        at: &str,
        look: LineLook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.fields.contains_key(at) {
            let line = cx.new(|cx| {
                let line = FormText::with_input(window, cx, |input| {
                    let input = input.with_placeholder(look.placeholder);
                    match look.max {
                        Some(max) => input.with_max_length(max),
                        None => input,
                    }
                });
                let line = match look.max {
                    Some(max) => line.count_to(max).in_dialog(),
                    None => line,
                };
                match look.quiet {
                    true => line.with_quiet_count(),
                    false => line,
                }
            });
            let words = self.written.words(at).cloned().unwrap_or_default();
            line.update(cx, |line, cx| line.set_text(&words, cx));
            let name = at.to_string();
            let heard = cx.subscribe(&line, move |this, _, event, cx| {
                this.heard(&name, *event, cx);
            });
            self.keep(at, Shape::Line(line), heard);
        }
        self.fields[at].shape.draw()
    }

    fn keep(&mut self, at: &str, shape: Shape, heard: Subscription) {
        let field = Field {
            shape,
            _heard: heard,
        };
        self.fields.insert(at.to_string(), field);
    }

    /// A field of one line with its label and what is wrong with it.
    pub(super) fn cell(
        &mut self,
        label: &'static str,
        at: &str,
        look: LineLook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let line = self.line(at, look, window, cx);
        let mistakes = self.mistakes.at(at);
        FormCell::new(label).close().mistakes(mistakes).child(line)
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

    /// The fields of a place on the map.
    fn location(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let plain = LineLook::default();
        let place = "Google Maps link, or latitude and longitude";
        vec![
            self.cell(place, "place", plain, window, cx)
                .into_any_element(),
            self.cell("Name of the place", "name", plain, window, cx)
                .optional()
                .into_any_element(),
            self.cell("Address", "address", plain, window, cx)
                .optional()
                .into_any_element(),
        ]
    }
}
