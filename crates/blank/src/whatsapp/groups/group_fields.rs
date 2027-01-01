//! The fields of a group, and what a person sees who gets its link.

use blank_protocol::whatsapp::{Group, Number};
use blank_theme::ActiveTheme;
use blank_ui::{PickChoice, PickList, PickListSize, whatsapp::Phone};
use blank_whatsapp::{
    Content, FileRef, Joining, SaveGroup,
    refusals::groups::number_has_none,
    rules::groups::{LONGEST_ABOUT, LONGEST_NAME},
};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, ImageSource, Window, div, prelude::*, px,
};

use super::group_form::GroupForm;
use crate::whatsapp::{
    Frame, Place,
    parts::{
        FileField, FormArea, FormCell, FormText, Mistakes, Notice, choice_card, form_section, phone,
    },
};

/// The fields by the names their mistakes go by.
pub const NAME: &str = "name";
pub const PHOTO: &str = "photo";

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
    /// The fields with what `group` holds, or empty ones for a new group on the first of
    /// `numbers`. The number of a group stays.
    pub fn new(
        group: Option<&Group>,
        mut numbers: Vec<String>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        if let Some(group) = group {
            numbers = vec![group.line.number.clone()];
        }
        let number = cx.new(|cx| {
            let chosen = numbers.first().cloned();
            let choices = numbers.into_iter();
            let choices = choices.map(|name| PickChoice::new(name.clone(), name));
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_choices(choices.collect())
                .with_chosen(chosen.unwrap_or_default())
                .with_disabled(group.is_some())
        });
        let name = cx.new(|cx| {
            let mut field = FormText::counted(LONGEST_NAME, window, cx);
            field.set_text(group.map_or("", |group| &group.line.name), cx);
            field
        });
        let about = cx.new(|cx| {
            let mut area = FormArea::new(ABOUT_HEIGHT, LONGEST_ABOUT, window, cx);
            area.set_text(group.map_or("", |group| &group.about), cx);
            area
        });
        Self {
            number,
            name,
            about,
            approved: group.is_some_and(|group| group.approved),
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
            group: None,
            name: self.name.read(cx).text(cx).trim().to_string(),
            about: Some(self.about.read(cx).text(cx).trim().to_string()),
            photo: None,
            number: number.map(str::to_string),
            joining: Some(joining),
        }
    }

    /// The fields under each other. `photo` is what the photo is called, and a group that is
    /// `made` keeps who can join it.
    pub fn sections(
        &self,
        mistakes: &Mistakes,
        photo: Option<String>,
        made: bool,
        cx: &mut Context<GroupForm>,
    ) -> [Div; 2] {
        let choose = cx.listener(|this, _, _, cx| this.choose_photo(cx));
        let photo = FileField::new("group-photo", choose)
            .empty("No photo yet")
            .name(photo)
            .bad(mistakes.is_bad(PHOTO));
        let photo = FormCell::new("Photo")
            .optional()
            .mistakes(mistakes.at(PHOTO))
            .child(photo);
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
            .child(self.joining(false, made, cx))
            .child(self.joining(true, made, cx));
        let joining = FormCell::new("Who can join").columns(4).child(joining);
        [
            form_section(true, cx)
                .child(FormCell::new("Number").child(self.number.clone()))
                .child(photo)
                .child(name)
                .child(about),
            form_section(false, cx).child(joining),
        ]
    }

    /// One of the two ways to join.
    fn joining(&self, approved: bool, made: bool, cx: &mut Context<GroupForm>) -> Div {
        let (id, words) = match approved {
            true => ("join-approved", "People you approve"),
            false => ("join-anyone", "Anyone with the link"),
        };
        let chosen = self.approved == approved;
        let card = choice_card(id, words, None, chosen, cx);
        let card = match made {
            true => card.opacity(0.7),
            false => {
                let over = cx.theme().colors.edge_over;
                card.cursor_pointer()
                    .when(!chosen, |this| {
                        this.hover(move |style| style.border_color(over))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_joining(approved, cx)))
            }
        };
        div().flex_1().min_w_0().child(card)
    }

    /// The link on the phone of somebody who got it, and what opens behind it.
    pub fn phone(&self, business: &str, photo: Option<ImageSource>, cx: &App) -> Phone {
        let name = self.name.read(cx).text(cx).trim();
        let about = self.about.read(cx).text(cx).trim();
        group_phone(business, name, about, photo, self.approved)
    }
}

/// A phone with the invite to a group.
pub fn group_phone(
    business: &str,
    name: &str,
    about: &str,
    photo: Option<ImageSource>,
    approved: bool,
) -> Phone {
    let invite = Content::GroupLink {
        text: String::new(),
        group: name.to_string(),
        link: String::new(),
        photo: photo.as_ref().map(|_| FileRef::default()),
        approved,
        id: String::new(),
    };
    invite_phone(business, invite, photo).joins(about.to_string())
}

/// A phone with the message that invites somebody to a group.
pub fn invite_phone(business: &str, invite: Content, photo: Option<ImageSource>) -> Phone {
    phone("group-phone", business.to_string())
        .says([invite])
        .pictures(move |_| photo.clone())
}

/// Why there can't be a group yet, and what helps.
pub fn no_number(frame: &Frame, numbers: &[Number], cx: &App) -> Div {
    let in_blank = numbers.iter().find(|number| !number.on_phone);
    let notice = match in_blank.or(numbers.first()) {
        // One with the blue tick is on a phone, so asking for the blue tick wouldn't help.
        Some(_) if numbers.iter().any(|number| number.blue_tick) => {
            Notice::new(number_has_none().why)
        }
        Some(number) => {
            let place = Place::BlueTick {
                number: number.name.clone(),
            };
            let words =
                "Only numbers with the blue tick can have groups. None of yours has it yet.";
            Notice::new(words).button(frame.opens("ask-blue-tick", "Ask for the blue tick", place))
        }
        None => return div(),
    };
    form_section(true, cx).child(div().col_span(4).child(notice))
}
