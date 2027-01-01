//! The fields of a sign-up link.

use blank_theme::ActiveTheme;
use blank_ui::{PickChoice, PickList, PickListSize, TextStyles};
use blank_whatsapp::{
    SaveSignupLink,
    rules::links::{LONGEST_PROMO_CODE, LONGEST_SIGNUP_NAME, LONGEST_SIGNUP_TEXT, PROMO_CODE},
};
use gpui::{App, Div, Entity, FocusHandle, Focusable, Window, div, prelude::*, px};

use crate::whatsapp::parts::{FormArea, FormCell, FormText, Mistakes, form_section};

/// The fields by the names their mistakes go by.
pub const NAME: &str = "name";
pub const NUMBER: &str = "number";
pub const SIGN_UP_FOR: &str = "sign_up_for";
pub const MESSAGE: &str = "message";
pub const CODE: &str = "code";
pub const SAVE_IN: &str = "save_in";
pub const POLICY: &str = "privacy_policy";
pub const WEBSITE: &str = "website";

/// What a new link says until somebody writes something else.
const FIRST_SIGN_UP_FOR: &str =
    "Get our offers on WhatsApp. Two a month, and you can stop at any time.";
const FIRST_MESSAGE: &str = "Thank you for signing up. Your code is {{promo_code}}.";
const FIRST_CODE: &str = "WELCOME5";

/// How high the fields of the two messages are.
const AREA_HEIGHT: f32 = 128.0;

/// The fields of a sign-up link.
pub struct SignUpFields {
    pub number: Entity<PickList>,
    pub save_in: Entity<PickList>,
    /// The fields of one line, and those of several, each by its name.
    pub lines: [(&'static str, Entity<FormText>); 4],
    pub areas: [(&'static str, Entity<FormArea>); 2],
}

/// What a new link begins with. Its number and its list are the first ones there are.
pub fn first_link(numbers: &[String], lists: &[String]) -> SaveSignupLink {
    SaveSignupLink {
        number: numbers.first().cloned().unwrap_or_default(),
        save_in: lists.first().cloned().unwrap_or_default(),
        sign_up_for: FIRST_SIGN_UP_FOR.to_string(),
        message: FIRST_MESSAGE.to_string(),
        code: FIRST_CODE.to_string(),
        on: true,
        ..SaveSignupLink::default()
    }
}

impl SignUpFields {
    /// The fields with what `link` holds.
    pub fn new(
        link: &SaveSignupLink,
        numbers: &[String],
        lists: &[String],
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let mut pick = |names: &[String], chosen: &String| {
            let choices = names.iter().cloned();
            let choices = choices.map(|name| PickChoice::new(name.clone(), name));
            let choices = choices.collect();
            cx.new(|cx| {
                PickList::new(window, cx)
                    .with_size(PickListSize::Tall)
                    .with_no_none()
                    .with_choices(choices)
                    .with_chosen(chosen.clone())
            })
        };
        let (number, save_in) = (pick(numbers, &link.number), pick(lists, &link.save_in));
        let mut line = |text: &str, max: Option<usize>| {
            cx.new(|cx| {
                let mut field = match max {
                    Some(max) => FormText::counted(max, window, cx),
                    None => {
                        FormText::with_input(window, cx, |input| input.with_placeholder("https://"))
                    }
                };
                field.set_text(text, cx);
                field
            })
        };
        let lines = [
            (NAME, line(&link.name, Some(LONGEST_SIGNUP_NAME))),
            (CODE, line(&link.code, Some(LONGEST_PROMO_CODE))),
            (POLICY, line(&link.privacy_policy, None)),
            (WEBSITE, line(&link.website, None)),
        ];
        // Meta keeps the privacy policy a link was made with.
        if link.was.is_some() && !link.privacy_policy.is_empty() {
            lines[2]
                .1
                .update(cx, |policy, cx| policy.set_disabled(true, cx));
        }
        let mut area = |text: &str, with_code: bool| {
            cx.new(|cx| {
                let area = FormArea::new(AREA_HEIGHT, LONGEST_SIGNUP_TEXT, window, cx);
                let mut area = if with_code { area.with_code() } else { area };
                area.set_text(text, cx);
                area
            })
        };
        let areas = [
            (SIGN_UP_FOR, area(&link.sign_up_for, false)),
            (MESSAGE, area(&link.message, true)),
        ];
        Self {
            number,
            save_in,
            lines,
            areas,
        }
    }

    /// The field of several lines with the message people get afterwards.
    fn message(&self) -> &Entity<FormArea> {
        &self.areas[1].1
    }

    /// Puts the place of the promo code at the end of that message, once.
    pub fn add_code(&self, cx: &mut App) {
        let code = format!("{{{{{PROMO_CODE}}}}}");
        let text = self.message().read(cx).text(cx).trim_end().to_string();
        let with = format!("{text} {code}").trim_start().to_string();
        if !text.contains(&code) && with.encode_utf16().count() <= LONGEST_SIGNUP_TEXT {
            let message = self.message().clone();
            message.update(cx, |message, cx| message.set_text(&with, cx));
        }
    }

    /// The link as it stands in the fields, in place of `was`.
    pub fn filled(&self, was: &SaveSignupLink, cx: &App) -> SaveSignupLink {
        let line = |at: usize| self.lines[at].1.read(cx).text(cx).trim().to_string();
        let area = |at: usize| self.areas[at].1.read(cx).text(cx).trim().to_string();
        let chosen = |list: &Entity<PickList>| list.read(cx).chosen().unwrap_or_default().into();
        SaveSignupLink {
            name: line(0),
            number: chosen(&self.number),
            sign_up_for: area(0),
            message: area(1),
            code: line(1),
            save_in: chosen(&self.save_in),
            privacy_policy: line(2),
            website: line(3),
            on: was.on,
            was: was.was.clone(),
        }
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        let line = self.lines.iter().find(|(known, _)| *known == name);
        let area = self.areas.iter().find(|(known, _)| *known == name);
        match name {
            NUMBER => Some(self.number.focus_handle(cx)),
            SAVE_IN => Some(self.save_in.focus_handle(cx)),
            _ => line
                .map(|(_, field)| field.focus_handle(cx))
                .or_else(|| Some(area?.1.focus_handle(cx))),
        }
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        for (name, field) in &self.lines {
            let bad = mistakes.is_bad(name);
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
        for (name, area) in &self.areas {
            let bad = mistakes.is_bad(name);
            area.update(cx, |area, cx| area.set_bad(bad, cx));
        }
        for (name, list) in [(NUMBER, &self.number), (SAVE_IN, &self.save_in)] {
            let bad = mistakes.is_bad(name);
            list.update(cx, |list, cx| list.set_bad(bad, cx));
        }
    }

    /// The fields in their three sections.
    pub fn sections(&self, mistakes: &Mistakes, cx: &App) -> [Div; 3] {
        let cell = |label: &'static str, name: &str| {
            let cell = FormCell::new(label).mistakes(mistakes.at(name));
            let line = self.lines.iter().find(|(known, _)| *known == name);
            cell.children(line.map(|(_, field)| field.clone()))
        };
        let written = self.areas[0].1.read(cx).text(cx).encode_utf16().count();
        let count = div()
            .mt(px(4.0))
            .text_right()
            .text_meta()
            .line_height(px(20.0))
            .text_color(cx.theme().colors.soft)
            .child(format!("{written}/{LONGEST_SIGNUP_TEXT}"));
        let shown = cell("Message", SIGN_UP_FOR).columns(4);
        let after = cell("Message after they sign up", MESSAGE).columns(4);
        [
            form_section(true, cx)
                .child(cell("Name", NAME))
                .child(cell("Number", NUMBER).child(self.number.clone()))
                .child(shown.child(self.areas[0].1.clone()).child(count)),
            form_section(false, cx)
                .child(after.child(self.message().clone()))
                .child(cell("Promo code", CODE).optional())
                .child(cell("Save people in", SAVE_IN).child(self.save_in.clone())),
            form_section(false, cx)
                .child(cell("Privacy policy", POLICY))
                .child(cell("Website", WEBSITE).optional()),
        ]
    }
}
