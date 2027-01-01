//! The fields of the windows, and the kinds of message with only a few of them.

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::{
    Content,
    rules::message::{LONGEST_BODY, LONGEST_BUTTON, LONGEST_FOOTER},
};
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, SharedString, Subscription, Window, div,
    prelude::*, px,
};

use super::{say::SayDialog, written::CALL_BUTTON_WORKS};
use crate::whatsapp::{
    Say,
    parts::{FormArea, FormCell, FormText},
};

/// How high the field for the message is.
pub const MESSAGE_HEIGHT: f32 = 88.0;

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

    /// Shows a line without letting it be changed.
    pub fn set_disabled(&self, disabled: bool, cx: &mut App) {
        if let Self::Line(line) = self {
            line.update(cx, |line, cx| line.set_disabled(disabled, cx));
        }
    }

    pub fn draw(&self) -> AnyElement {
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
            Say::Buttons => self.reply_buttons(window, cx),
            Say::List => self.list(window, cx),
            Say::Link => self.link(window, cx),
            Say::CallButton => self.call_button(window, cx),
            Say::Cards => self.carousel(window, cx),
            Say::Location => self.location(window, cx),
            Say::Contact => self.contact(window, cx),
            Say::Show(what) => self.show(what, window, cx),
        };
        let cells = cells.into_iter();
        cells
            .map(|cell| div().flex_none().child(cell).into_any_element())
            .collect()
    }

    /// The fields of a message with a button that opens a page.
    fn link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.header(window, cx).into_any_element(),
            self.message(LONGEST_BODY, window, cx).into_any_element(),
            self.button_text("label", window, cx).into_any_element(),
            self.cell("Link", "address", LineLook::default(), window, cx)
                .into_any_element(),
            self.footer(window, cx).into_any_element(),
        ]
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
        let shape = &self.fields[at].shape;
        if self.hold.as_deref() == Some(at) {
            self.hold = None;
            if let Shape::Line(line) = shape {
                let focus = line.focus_handle(cx);
                window.focus(&focus, cx);
            }
        }
        shape.draw()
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

    /// The words of the button.
    pub(super) fn button_text(
        &mut self,
        at: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        self.cell("Button text", at, counted(LONGEST_BUTTON), window, cx)
    }

    pub(super) fn footer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        self.cell("Footer", "footer", counted(LONGEST_FOOTER), window, cx)
            .optional()
    }

    /// A field with a list of choices. `picked` takes the key of the one that was taken.
    pub(super) fn pick(
        &mut self,
        name: &'static str,
        choices: impl IntoIterator<Item = (SharedString, SharedString)>,
        chosen: SharedString,
        picked: fn(&mut Self, &str, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PickList> {
        let (list, _) = self.picks.entry(name).or_insert_with(|| {
            let choices = choices.into_iter();
            let choices = choices.map(|(key, words)| PickChoice::new(key, words));
            let choices = choices.collect();
            let list = cx.new(|cx| {
                PickList::new(window, cx)
                    .with_no_none()
                    .with_choices(choices)
                    .with_chosen(chosen)
                    .with_size(PickListSize::Tall)
            });
            let heard = cx.subscribe(&list, move |this, _, event: &PickListEvent, cx| {
                if let PickListEvent::Picked(Some(key)) = event {
                    picked(this, key, cx);
                }
            });
            (list, heard)
        });
        list.clone()
    }

    /// The fields of a message with a button that calls the business.
    fn call_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let works = CALL_BUTTON_WORKS.map(|(minutes, words)| {
            let key: SharedString = minutes.to_string().into();
            (key, words.into())
        });
        let chosen = match &self.written.content {
            Content::CallButton { minutes, .. } => minutes.unwrap_or_default().to_string(),
            _ => String::new(),
        };
        let list = self.pick(
            "minutes",
            works,
            chosen.into(),
            |this, key, cx| {
                if let Content::CallButton { minutes, .. } = &mut this.written.content {
                    *minutes = key.parse().ok();
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        vec![
            self.message(LONGEST_BODY, window, cx).into_any_element(),
            self.button_text("label", window, cx).into_any_element(),
            FormCell::new("The button works for")
                .close()
                .child(list)
                .into_any_element(),
        ]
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

/// A field that counts its characters against the most it holds.
pub fn counted(max: usize) -> LineLook {
    LineLook {
        max: Some(max),
        ..LineLook::default()
    }
}

/// Two cells side by side, each half as wide as the form.
pub fn halves(left: impl IntoElement, right: Option<impl IntoElement>) -> Div {
    div()
        .flex()
        .gap(px(16.0))
        .child(div().flex_1().min_w_0().child(left))
        .child(div().flex_1().min_w_0().children(right))
}
