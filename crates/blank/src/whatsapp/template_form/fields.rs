//! The fields of the form. The template is what counts: each time the form is drawn, a field
//! that says something else takes the words of the template.

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, SharedString, Styled, Subscription,
    Window, canvas, prelude::*, px,
};

use super::{
    TemplateForm,
    selling::name_of_mistake,
    words::{read, write},
};
use crate::whatsapp::parts::{FormArea, FormCell, FormFieldEvent, FormText};

/// A field for words.
#[derive(Clone)]
pub enum Field {
    Line(Entity<FormText>),
    Area(Entity<FormArea>),
}

impl Field {
    pub fn text(&self, cx: &App) -> String {
        match self {
            Self::Line(line) => line.read(cx).text(cx).to_string(),
            Self::Area(area) => area.read(cx).text(cx).to_string(),
        }
    }

    /// Shows `words`, and whether something in them is wrong.
    pub fn show(&self, words: &str, bad: bool, cx: &mut App) {
        let same = self.text(cx) == words;
        match self {
            Self::Line(line) => line.update(cx, |line, cx| {
                if !same {
                    line.set_text(words, cx);
                }
                line.set_bad(bad, cx);
            }),
            Self::Area(area) => area.update(cx, |area, cx| {
                if !same {
                    area.set_text(words, cx);
                }
                area.set_bad(bad, cx);
            }),
        }
    }

    /// Types `text` where the caret is, and holds the field.
    pub fn insert(&self, text: &str, window: &mut Window, cx: &mut App) {
        match self {
            Self::Line(line) => line.update(cx, |line, cx| line.insert(text, window, cx)),
            Self::Area(area) => area.update(cx, |area, cx| area.insert(text, window, cx)),
        }
    }

    pub fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Line(line) => line.focus_handle(cx),
            Self::Area(area) => area.focus_handle(cx),
        }
    }
}

/// What a field with a list of choices offers.
pub struct Offer {
    choices: Vec<PickChoice>,
    chosen: SharedString,
    empty: &'static str,
}

impl Offer {
    /// These choices, with the one whose key is `chosen`.
    pub fn new(
        choices: impl IntoIterator<Item = PickChoice>,
        chosen: impl Into<SharedString>,
    ) -> Self {
        Self {
            choices: choices.into_iter().collect(),
            chosen: chosen.into(),
            empty: "Choose",
        }
    }

    /// What the field says while nothing is chosen.
    pub fn empty(mut self, words: &'static str) -> Self {
        self.empty = words;
        self
    }
}

/// A field with a list of choices.
pub struct Pick {
    list: Entity<PickList>,
    choices: Vec<PickChoice>,
    _heard: Subscription,
}

impl TemplateForm {
    /// The field of one line for the words at `at`, made by `make` when it is new.
    pub(super) fn line(
        &mut self,
        at: &str,
        make: impl FnOnce(&mut Window, &mut Context<FormText>) -> FormText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormText> {
        let known = self.fields.get(at).and_then(|(field, _)| match field {
            Field::Line(line) => Some(line.clone()),
            Field::Area(_) => None,
        });
        let line = known.unwrap_or_else(|| {
            let line = cx.new(|cx| make(window, cx));
            let name = at.to_string();
            let heard = cx.subscribe_in(&line, window, move |this, _, event, window, cx| {
                this.field_said(&name, *event, window, cx);
            });
            let field = Field::Line(line.clone());
            self.fields.insert(at.to_string(), (field, heard));
            line
        });
        self.show_field(at, cx);
        line
    }

    /// The field of several lines for the words at `at`, made by `make` when it is new.
    pub(super) fn area(
        &mut self,
        at: &str,
        make: impl FnOnce(&mut Window, &mut Context<FormArea>) -> FormArea,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormArea> {
        let known = self.fields.get(at).and_then(|(field, _)| match field {
            Field::Area(area) => Some(area.clone()),
            Field::Line(_) => None,
        });
        let area = known.unwrap_or_else(|| {
            let area = cx.new(|cx| make(window, cx));
            let name = at.to_string();
            let heard = cx.subscribe_in(&area, window, move |this, _, event, window, cx| {
                this.field_said(&name, *event, window, cx);
            });
            let field = Field::Area(area.clone());
            self.fields.insert(at.to_string(), (field, heard));
            area
        });
        self.show_field(at, cx);
        area
    }

    fn show_field(&self, at: &str, cx: &mut Context<Self>) {
        let words = read(&self.template, at);
        if let Some(((field, _), words)) = self.fields.get(at).zip(words) {
            field.show(&words, self.mistakes.is_bad(name_of_mistake(at)), cx);
        }
    }

    fn field_said(
        &mut self,
        at: &str,
        event: FormFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((field, _)) = self.fields.get(at) else {
            return;
        };
        let words = field.text(cx);
        match event {
            FormFieldEvent::Changed => {
                // The field only took over what the template says.
                if read(&self.template, at).is_none_or(|known| known == words) {
                    return;
                }
                write(&mut self.template, at, words);
                self.mistakes.typed(name_of_mistake(at));
                self.changed(cx);
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(name_of_mistake(at), !words.is_empty()),
            FormFieldEvent::VariableWanted => self.add_variable(at, window, cx),
            FormFieldEvent::Removed => self.remove_reply(at, cx),
        }
        cx.notify();
    }

    /// A field with a list of choices. `picked` takes the key of the one that was taken.
    pub(super) fn pick(
        &mut self,
        at: &str,
        offer: Offer,
        picked: impl Fn(&mut Self, &str, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PickList> {
        let Offer {
            choices,
            chosen,
            empty,
        } = offer;
        let chosen = Some(chosen).filter(|chosen| !chosen.is_empty());
        let pick = self.picks.entry(at.to_string()).or_insert_with(|| {
            let many = choices.len() >= SEARCH_FROM;
            let list = cx.new(|cx| {
                let list = PickList::new(window, cx)
                    .with_no_none()
                    .with_placeholder(empty)
                    .with_choices(choices.clone())
                    .with_size(PickListSize::Tall);
                if many { list.with_filter() } else { list }
            });
            let heard = cx.subscribe(&list, move |this, _, event: &PickListEvent, cx| {
                if let PickListEvent::Picked(Some(key)) = event {
                    picked(this, key, cx);
                }
            });
            Pick {
                list,
                choices: choices.clone(),
                _heard: heard,
            }
        });
        let other = pick.choices != choices;
        pick.choices.clone_from(&choices);
        let bad = self.mistakes.is_bad(at);
        pick.list.update(cx, |list, cx| {
            if other {
                list.set_choices(choices, cx);
            }
            if list.chosen() != chosen.as_deref() {
                list.set_chosen(chosen, cx);
            }
            list.set_bad(bad, cx);
        });
        pick.list.clone()
    }

    /// A cell for the field at `at`, with what is wrong in it. The form knows where it stands
    /// and can bring it into sight.
    pub(super) fn cell(
        &self,
        label: impl Into<SharedString>,
        at: &str,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let (this, place) = (cx.weak_entity(), at.to_string());
        FormCell::new(label)
            .mistakes(self.mistakes.at(at))
            .on_fix(move |fix, _, cx| {
                this.update(cx, |this, cx| this.put_right(&place, fix, cx))
                    .ok();
            })
            .child(self.place_mark(at))
    }

    /// Nothing to see: it remembers how far down the field at `at` stands.
    pub(super) fn place_mark(&self, at: &str) -> impl IntoElement + use<> {
        let (places, at) = (self.places.clone(), at.to_string());
        canvas(
            move |bounds, _, _| {
                places.borrow_mut().insert(at, bounds.origin.y);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size(px(0.0))
    }
}

/// A list with more choices than this has a search line.
const SEARCH_FROM: usize = 15;
