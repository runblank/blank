//! The fields of a link, and what a person sees who opens it.

use blank_protocol::whatsapp::{LinkLine, Number, Opens};
use blank_theme::ActiveTheme;
use blank_ui::{
    PickChoice, PickList, PickListSize, Segmented, TextStyles, icons,
    whatsapp::{Page, Phone},
};
use blank_whatsapp::{
    LinkOpens, SaveLink,
    rules::links::{LONGEST_FIRST_MESSAGE, LONGEST_NAME},
};
use gpui::{App, Div, Entity, FocusHandle, Focusable, SharedString, Window, div, prelude::*, px};

use crate::whatsapp::parts::{FormArea, FormCell, FormText, Mistakes, Notice, form_section, phone};

/// The fields by the names their mistakes go by.
pub const NAME: &str = "name";
pub const NUMBER: &str = "number";
pub const FIRST_MESSAGE: &str = "first_message";

/// How high the field of the first message is.
const MESSAGE_HEIGHT: f32 = 76.0;

/// What a link opens, as the choice between them knows it.
const CHAT: &str = "chat";
const CALL: &str = "call";

/// The fields of a link.
pub struct LinkFields {
    pub name: Entity<FormText>,
    pub number: Entity<PickList>,
    pub opens: Entity<Segmented>,
    pub message: Entity<FormArea>,
}

impl LinkFields {
    /// The fields with what `link` holds, or empty ones for a new link to the first number.
    /// Where a link leads stays as it is, because it may be on paper already.
    pub fn new(
        link: Option<&LinkLine>,
        numbers: &[Number],
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let name = cx.new(|cx| {
            let mut field = FormText::counted(LONGEST_NAME, window, cx);
            field.set_text(link.map_or("", |link| &link.name), cx);
            field
        });
        let message = cx.new(|cx| {
            let mut area = FormArea::new(MESSAGE_HEIGHT, LONGEST_FIRST_MESSAGE, window, cx);
            area.set_text(link.map_or("", |link| &link.text), cx);
            area
        });
        let number = cx.new(|cx| {
            let first = numbers.first().map(|number| &number.name);
            let chosen = link.map(|link| &link.number).or(first);
            let names = numbers.iter().map(|number| number.name.clone());
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_choices(
                    names
                        .map(|name| PickChoice::new(name.clone(), name))
                        .collect(),
                )
                .with_chosen(chosen.cloned().unwrap_or_default())
                .with_disabled(link.is_some())
        });
        let calls = link.is_some_and(|link| link.opens == Opens::Call);
        let opens = cx.new(|cx| {
            let choices = vec![PickChoice::new(CHAT, "Chat"), PickChoice::new(CALL, "Call")];
            Segmented::new(cx)
                .with_choices(choices)
                .with_chosen(if calls { CALL } else { CHAT })
                .with_icon(CHAT, icons::MESSAGE_CIRCLE)
                .with_icon(CALL, icons::PHONE)
                .like_field()
                .tall()
                .full()
        });
        let fields = Self {
            name,
            number,
            opens,
            message,
        };
        if link.is_some() {
            fields.turn_off(Some(if calls { CHAT } else { CALL }), cx);
        }
        fields
    }

    /// Turns off what the link can't open.
    fn turn_off(&self, off: Option<&'static str>, cx: &mut App) {
        let off = off.into_iter().map(SharedString::from).collect();
        self.opens.update(cx, |opens, cx| opens.set_off(off, cx));
    }

    /// Lets a new link open a call only when the chosen number takes calls in Blank.
    pub fn let_call(&self, takes_calls: bool, cx: &mut App) {
        self.turn_off((!takes_calls).then_some(CALL), cx);
        if !takes_calls && self.calls(cx) {
            let opens = &self.opens;
            opens.update(cx, |opens, cx| opens.set_chosen(Some(CHAT.into()), cx));
        }
    }

    fn calls(&self, cx: &App) -> bool {
        self.opens.read(cx).chosen() == Some(CALL)
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        match name {
            NAME => Some(self.name.focus_handle(cx)),
            FIRST_MESSAGE => Some(self.message.focus_handle(cx)),
            _ => None,
        }
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        let bad = mistakes.is_bad(NAME);
        self.name.update(cx, |field, cx| field.set_bad(bad, cx));
        let bad = mistakes.is_bad(FIRST_MESSAGE);
        self.message.update(cx, |area, cx| area.set_bad(bad, cx));
    }

    /// The link as it stands in the fields, in place of the one named `was`.
    pub fn filled(&self, was: Option<&String>, cx: &App) -> SaveLink {
        let calls = self.calls(cx);
        let message = self.message.read(cx).text(cx).trim();
        SaveLink {
            name: self.name.read(cx).text(cx).trim().to_string(),
            number: self
                .number
                .read(cx)
                .chosen()
                .unwrap_or_default()
                .to_string(),
            opens: if calls {
                LinkOpens::Call
            } else {
                LinkOpens::Chat
            },
            first_message: if calls { "" } else { message }.to_string(),
            was: was.cloned(),
        }
    }

    /// The fields under each other, and over them why no link can lead to the number.
    pub fn section(&self, mistakes: &Mistakes, full: Option<String>, cx: &App) -> Div {
        let written = self.message.read(cx).text(cx).encode_utf16().count();
        let count = div()
            .mt(px(4.0))
            .text_right()
            .text_meta()
            .line_height(px(18.0))
            .text_color(cx.theme().colors.soft)
            .child(format!("{written}/{LONGEST_FIRST_MESSAGE}"));
        let message = FormCell::new("First message")
            .optional()
            .columns(4)
            .mistakes(mistakes.at(FIRST_MESSAGE))
            .child(self.message.clone())
            .child(count);
        let full = full.map(|why| div().col_span(4).child(Notice::new(why)));
        let name = FormCell::new("Name").mistakes(mistakes.at(NAME));
        let opens = FormCell::new("What it opens").columns(4);
        form_section(true, cx)
            .children(full)
            .child(name.child(self.name.clone()))
            .child(FormCell::new("Number").child(self.number.clone()))
            .child(opens.child(self.opens.clone()))
            .when(!self.calls(cx), |this| this.child(message))
    }

    /// What a person sees who opens the link.
    pub fn phone(&self, business: &str, cx: &App) -> Phone {
        let phone = phone("link-phone", business.to_string());
        if self.calls(cx) {
            return phone.page(Page::Calling);
        }
        phone.typed(self.message.read(cx).text(cx).trim().to_string())
    }
}
