//! The fields of a group, and what a person sees who gets its link.

use blank_theme::ActiveTheme;
use blank_ui::{PickChoice, PickList, PickListSize, whatsapp::Phone};
use blank_whatsapp::{
    Content, Joining, SaveGroup,
    rules::groups::{LONGEST_ABOUT, LONGEST_NAME},
};
use gpui::{App, Context, Div, Entity, FocusHandle, Focusable, Window, div, prelude::*, px};

use super::group_form::GroupForm;
use crate::whatsapp::parts::{
    FormArea, FormCell, FormText, Mistakes, choice_card, form_section, phone,
};

/// The field of the name, as its mistakes call it.
pub const NAME: &str = "name";

/// How high the field of the description is.
const ABOUT_HEIGHT: f32 = 130.0;

/// The fields of a group.
pub struct GroupFields {
    pub number: Entity<PickList>,
    pub name: Entity<FormText>,
    pub about: Entity<FormArea>,
    /// Somebody of the team lets each person in.
    pub approved: bool,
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
            approved: false,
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

    /// The group as it stands in the fields. Its number and who can join are set once.
    pub fn filled(&self, cx: &App) -> SaveGroup {
        let joining = match self.approved {
            true => Joining::Approved,
            false => Joining::Anyone,
        };
        let number = self.number.read(cx).chosen();
        SaveGroup {
            name: self.name.read(cx).text(cx).trim().to_string(),
            about: Some(self.about.read(cx).text(cx).trim().to_string()),
            number: number.map(str::to_string),
            joining: Some(joining),
            ..SaveGroup::default()
        }
    }

    /// The fields under each other.
    pub fn sections(&self, mistakes: &Mistakes, cx: &mut Context<GroupForm>) -> [Div; 2] {
        let name = FormCell::new("Name")
            .columns(4)
            .mistakes(mistakes.at(NAME))
            .child(self.name.clone());
        let about = FormCell::new("Description")
            .optional()
            .columns(4)
            .child(self.about.clone());
        let joining = div()
            .flex()
            .gap(px(8.0))
            .child(self.joining(false, cx))
            .child(self.joining(true, cx));
        let joining = FormCell::new("Who can join").columns(4).child(joining);
        [
            form_section(true, cx)
                .child(FormCell::new("Number").child(self.number.clone()))
                .child(name)
                .child(about),
            form_section(false, cx).child(joining),
        ]
    }

    /// One of the two ways to join.
    fn joining(&self, approved: bool, cx: &mut Context<GroupForm>) -> Div {
        let (id, words) = match approved {
            true => ("join-approved", "People you approve"),
            false => ("join-anyone", "Anyone with the link"),
        };
        let chosen = self.approved == approved;
        let card = choice_card(id, words, None, chosen, cx);
        let over = cx.theme().colors.edge_over;
        let card = card
            .cursor_pointer()
            .when(!chosen, |this| {
                this.hover(move |style| style.border_color(over))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.set_joining(approved, cx)));
        div().flex_1().min_w_0().child(card)
    }

    /// The link on the phone of somebody who got it, and what opens behind it.
    pub fn phone(&self, business: &str, cx: &App) -> Phone {
        let name = self.name.read(cx).text(cx).trim();
        let about = self.about.read(cx).text(cx).trim();
        group_phone(business, name, about, self.approved)
    }
}

/// A phone with the invite to a group.
fn group_phone(business: &str, name: &str, about: &str, approved: bool) -> Phone {
    let invite = Content::GroupLink {
        text: String::new(),
        group: name.to_string(),
        link: String::new(),
        photo: None,
        approved,
        id: String::new(),
    };
    phone("group-phone", business.to_string())
        .says([invite])
        .joins(about.to_string())
}
