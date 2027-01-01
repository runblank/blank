//! What a template is: its category, its name, its language, its kind, and how long Meta tries
//! to deliver it.

use blank_ui::{PickChoice, PickList, Segmented, SegmentedEvent, icons};
use blank_whatsapp::{
    Category, LANGUAGES,
    rules::template::{LONGEST_NAME, kinds_of, latest_delivery, settle},
};
use gpui::{Context, Div, Entity, IntoElement, Window, prelude::*};

use super::{TemplateForm, fields::Offer};
use crate::whatsapp::{
    TemplateStart,
    parts::{FormCell, FormText, form_section},
};

/// The categories with their icons, in the order of the form.
const CATEGORIES: [(Category, &[u8]); 3] = [
    (Category::Marketing, icons::MEGAPHONE),
    (Category::Utility, icons::BELL),
    (Category::Authentication, icons::KEY_ROUND),
];

/// A name holds only small letters, numbers and lines.
pub fn name_letter(letter: char) -> char {
    match letter.to_ascii_lowercase() {
        letter if letter.is_ascii_alphanumeric() => letter,
        _ => '_',
    }
}

impl TemplateForm {
    /// The first section of the form.
    pub(super) fn about(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let category = self.category_field(cx);
        let name = self.line(
            "name",
            |window, cx| {
                FormText::with_input(window, cx, |input| {
                    input
                        .with_max_length(LONGEST_NAME)
                        .with_letters(name_letter)
                })
                .count_to(LONGEST_NAME)
            },
            window,
            cx,
        );
        // What Meta has keeps them. Until the template is read, nobody knows whether it has it.
        let edits = matches!(self.start, TemplateStart::Edit(_));
        let fixed = self.draft.at_meta.unwrap_or(edits);
        name.update(cx, |name, cx| name.set_disabled(fixed, cx));
        let language = self.pick(
            "language",
            Offer::new(
                LANGUAGES.map(|(name, _)| PickChoice::new(name, name)),
                self.template.language.clone(),
            ),
            |this, key, cx| {
                this.template.language = key.to_string();
                this.changed(cx);
            },
            window,
            cx,
        );
        let offers = self.beside.offers.as_ref();
        let accepted = offers.is_some_and(|offers| offers.terms_accepted_at.is_some());
        let by_meta = match self.template.category {
            Category::Marketing if accepted => self.by_meta(cx),
            _ => Vec::new(),
        };
        let kind = self.kind_field(window, cx);
        for list in [&language, &kind] {
            list.update(cx, |list, cx| list.set_disabled(fixed, cx));
        }
        form_section(true, cx)
            .child(FormCell::new("Category").columns(4).child(category))
            .child(self.cell("Template name", "name", cx).child(name))
            .child(FormCell::new("Language").child(language))
            .child(FormCell::new("Type").child(kind))
            .child(
                FormCell::new("Stop trying to deliver after")
                    .child(self.delivery_field(window, cx)),
            )
            .children(by_meta)
    }

    fn category_field(&mut self, cx: &mut Context<Self>) -> Entity<Segmented> {
        let chosen = self.template.category.name();
        let (field, _) = self.category.get_or_insert_with(|| {
            let choices = CATEGORIES.map(|(category, _)| {
                let name = category.name();
                PickChoice::new(name, name)
            });
            let field = cx.new(|cx| {
                let field = Segmented::new(cx).like_field().tall().full();
                let field = field.with_choices(choices.to_vec()).with_chosen(chosen);
                CATEGORIES.iter().fold(field, |field, (category, icon)| {
                    field.with_icon(category.name(), icon)
                })
            });
            let heard = cx.subscribe(&field, |this, _, event, cx| {
                let SegmentedEvent::Picked(key) = event;
                let mut known = CATEGORIES.iter().map(|(category, _)| *category);
                if let Some(category) = known.find(|category| category.name() == key.as_ref()) {
                    this.set_category(category, cx);
                }
            });
            (field, heard)
        });
        field.update(cx, |field, cx| {
            field.set_chosen(Some(chosen.into()), cx);
            let locked = match self.active {
                true => CATEGORIES
                    .map(|(category, _)| category.name().into())
                    .to_vec(),
                false => Vec::new(),
            };
            field.set_off(locked, cx);
        });
        field.clone()
    }

    fn set_category(&mut self, category: Category, cx: &mut Context<Self>) {
        if self.template.category == category {
            return;
        }
        self.template.category = category;
        self.template.deliver_within = None;
        let kinds = kinds_of(category);
        let now = self.template.kind.name();
        if !kinds.iter().any(|kind| kind.name() == now)
            && let Some(usual) = kinds.into_iter().next()
        {
            self.template.kind = usual;
            self.forget_kind();
        }
        // A login code has Meta's own words. The others stay in the form for the way back.
        if category != Category::Authentication {
            settle(&mut self.template);
        }
        for place in 0..self.template.buttons.len() {
            self.mistakes.reached(&format!("buttons.{place}.kind"));
        }
        self.changed(cx);
    }

    fn kind_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<PickList> {
        let shown = self.template.kind.name();
        let kinds = kinds_of(self.template.category);
        let mut names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        if !names.contains(&shown) {
            names.push(shown);
        }
        let choices = names.into_iter().map(|name| PickChoice::new(name, name));
        self.pick(
            "kind",
            Offer::new(choices, shown),
            |this, key, cx| {
                let kinds = kinds_of(this.template.category);
                let taken = kinds.into_iter().find(|kind| kind.name() == key);
                if let Some(kind) = taken
                    && kind.name() != this.template.kind.name()
                {
                    this.set_kind(kind, cx);
                }
            },
            window,
            cx,
        )
    }

    fn delivery_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let times = latest_delivery(self.template.category);
        let usual = times.first().map_or(0, |(seconds, _)| *seconds);
        let chosen = self.template.deliver_within.unwrap_or(usual);
        let choices = times
            .iter()
            .map(|(seconds, words)| PickChoice::new(seconds.to_string(), *words));
        self.pick(
            "deliver_within",
            Offer::new(choices, chosen.to_string()),
            |this, key, cx| {
                let times = latest_delivery(this.template.category);
                let usual = times.first().map(|(seconds, _)| *seconds);
                this.template.deliver_within =
                    key.parse().ok().filter(|taken| Some(*taken) != usual);
                this.changed(cx);
            },
            window,
            cx,
        )
    }
}
