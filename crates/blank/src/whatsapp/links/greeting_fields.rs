//! The fields of an ad greeting.

use blank_protocol::whatsapp::AdGreeting;
use blank_ui::whatsapp::Phone;
use blank_whatsapp::{
    SaveAdGreeting,
    rules::links::{LONGEST_FIRST_MESSAGE, LONGEST_GREETING, LONGEST_NAME},
};
use gpui::{App, Div, Entity, FocusHandle, Focusable, Window, prelude::*};

use super::{greeting::greeting_phone, questions::Questions};
use crate::whatsapp::parts::{FormArea, FormCell, FormText, Mistakes, form_section};

/// The fields by the names their mistakes go by.
pub const NAME: &str = "name";
pub const TEXT: &str = "text";
pub const QUESTIONS: &str = "questions";
pub const FIRST_MESSAGE: &str = "first_message";

/// How high the field of the greeting is.
const GREETING_HEIGHT: f32 = 76.0;

/// The fields of an ad greeting.
pub struct GreetingFields {
    pub name: Entity<FormText>,
    pub text: Entity<FormArea>,
    pub questions: Entity<Questions>,
    pub first_message: Entity<FormText>,
}

impl GreetingFields {
    /// The fields with this name and what `greeting` holds, or empty ones with room for a
    /// first question.
    pub fn new(
        name: &str,
        greeting: Option<&AdGreeting>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let mut counted = |text: &str, max: usize, window: &mut Window| {
            cx.new(|cx| {
                let mut field = FormText::counted(max, window, cx);
                field.set_text(text, cx);
                field
            })
        };
        let name = counted(name, LONGEST_NAME, window);
        let first_message = greeting.map_or("", |greeting| &greeting.first_message);
        let first_message = counted(first_message, LONGEST_FIRST_MESSAGE, window);
        let text = cx.new(|cx| {
            let mut area = FormArea::new(GREETING_HEIGHT, LONGEST_GREETING, window, cx);
            area.set_text(greeting.map_or("", |greeting| &greeting.text), cx);
            area
        });
        let mut questions = greeting.map_or_else(Vec::new, |greeting| greeting.questions.clone());
        if questions.is_empty() {
            questions.push(String::new());
        }
        Self {
            name,
            text,
            questions: cx.new(|cx| Questions::new(&questions, window, cx)),
            first_message,
        }
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        match name {
            NAME => Some(self.name.focus_handle(cx)),
            TEXT => Some(self.text.focus_handle(cx)),
            QUESTIONS => self.questions.read(cx).first(cx),
            FIRST_MESSAGE => Some(self.first_message.focus_handle(cx)),
            _ => None,
        }
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        let texts = [(&self.name, NAME), (&self.first_message, FIRST_MESSAGE)];
        for (field, name) in texts {
            let bad = mistakes.is_bad(name);
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
        let bad = mistakes.is_bad(TEXT);
        self.text.update(cx, |area, cx| area.set_bad(bad, cx));
        let bad = mistakes.is_bad(QUESTIONS);
        self.questions.update(cx, |list, cx| list.set_bad(bad, cx));
    }

    /// The greeting as it stands in the fields, as a new one for every number.
    pub fn filled(&self, cx: &App) -> SaveAdGreeting {
        let text = |field: &Entity<FormText>| field.read(cx).text(cx).trim().to_string();
        SaveAdGreeting {
            name: text(&self.name),
            number: None,
            text: self.text.read(cx).text(cx).trim().to_string(),
            questions: self.questions.read(cx).written(cx),
            first_message: text(&self.first_message),
            was: None,
        }
    }

    /// The two sections of the form.
    pub fn sections(&self, mistakes: &Mistakes, cx: &App) -> [Div; 2] {
        let cell = |label, key| {
            let cell = FormCell::new(label).columns(4);
            cell.mistakes(mistakes.at(key))
        };
        let questions = cell("Questions they can tap", QUESTIONS).optional();
        let first_message = cell("First message, filled in for them", FIRST_MESSAGE).optional();
        [
            form_section(true, cx)
                .child(cell("Name", NAME).child(self.name.clone()))
                .child(cell("Greeting", TEXT).child(self.text.clone())),
            form_section(false, cx)
                .child(questions.child(self.questions.clone()))
                .child(first_message.child(self.first_message.clone())),
        ]
    }

    /// What a person sees first who comes from the ad.
    pub fn phone(&self, business: &str, cx: &App) -> Phone {
        let now = self.filled(cx);
        greeting_phone(business, &now.text, &now.questions, &now.first_message)
    }
}
