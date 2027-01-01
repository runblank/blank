//! The fields of a group.

use blank_ui::{PickChoice, PickList, PickListSize};
use blank_whatsapp::{
    SaveGroup,
    rules::groups::{LONGEST_ABOUT, LONGEST_NAME},
};
use gpui::{App, Div, Entity, FocusHandle, Focusable, Window, prelude::*};

use crate::whatsapp::parts::{FormArea, FormCell, FormText, Mistakes, form_section};

/// The field of the name, as its mistakes call it.
pub const NAME: &str = "name";

/// How high the field of the description is.
const ABOUT_HEIGHT: f32 = 130.0;

/// The fields of a group.
pub struct GroupFields {
    pub number: Entity<PickList>,
    pub name: Entity<FormText>,
    pub about: Entity<FormArea>,
}

impl GroupFields {
    /// Empty fields for a group on the first of `numbers`.
    pub fn new(numbers: Vec<String>, window: &mut Window, cx: &mut App) -> Self {
        let number = cx.new(|cx| {
            let chosen = numbers.first().cloned();
            let choices = numbers.into_iter();
            let choices = choices.map(|name| PickChoice::new(name.clone(), name));
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_choices(choices.collect())
                .with_chosen(chosen.unwrap_or_default())
        });
        let name = cx.new(|cx| FormText::counted(LONGEST_NAME, window, cx));
        let about = cx.new(|cx| FormArea::new(ABOUT_HEIGHT, LONGEST_ABOUT, window, cx));
        Self {
            number,
            name,
            about,
        }
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        match name {
            NAME => Some(self.name.focus_handle(cx)),
            "about" => Some(self.about.focus_handle(cx)),
            _ => None,
        }
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        let bad = mistakes.is_bad(NAME);
        self.name.update(cx, |field, cx| field.set_bad(bad, cx));
    }

    /// The group as it stands in the fields.
    pub fn filled(&self, cx: &App) -> SaveGroup {
        let number = self.number.read(cx).chosen();
        SaveGroup {
            name: self.name.read(cx).text(cx).trim().to_string(),
            about: Some(self.about.read(cx).text(cx).trim().to_string()),
            number: number.map(str::to_string),
            ..SaveGroup::default()
        }
    }

    /// The fields under each other.
    pub fn section(&self, mistakes: &Mistakes, cx: &App) -> Div {
        let name = FormCell::new("Name")
            .columns(4)
            .mistakes(mistakes.at(NAME))
            .child(self.name.clone());
        let about = FormCell::new("Description")
            .optional()
            .columns(4)
            .child(self.about.clone());
        form_section(true, cx)
            .child(FormCell::new("Number").child(self.number.clone()))
            .child(name)
            .child(about)
    }
}
