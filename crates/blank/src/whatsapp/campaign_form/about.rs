//! What a campaign is called, and from which number it goes out.

use blank_protocol::whatsapp::Number;
use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use gpui::{App, Context, Div, Entity, Subscription, Window, prelude::*};

use super::{CampaignForm, numbers};
use crate::whatsapp::parts::{FormCell, FormFieldEvent, FormText, form_section};

/// The fields of the first section.
pub struct AboutFields {
    name: Entity<FormText>,
    from: Entity<PickList>,
    /// The names of the numbers that are offered.
    numbers: Vec<String>,
    _heard: [Subscription; 2],
}

impl AboutFields {
    fn new(window: &mut Window, cx: &mut Context<CampaignForm>) -> Self {
        let name = cx.new(|cx| FormText::new(window, cx));
        let from = cx.new(|cx| {
            PickList::new(window, cx)
                .with_no_none()
                .with_size(PickListSize::Tall)
        });
        let heard = [
            cx.subscribe(&name, |this, name, event, cx| {
                let words = name.read(cx).text(cx).to_string();
                if *event == FormFieldEvent::Changed && this.written.name != words {
                    this.written.name = words;
                    this.changed(cx);
                }
            }),
            cx.subscribe(&from, |this, _, event, cx| {
                if let PickListEvent::Picked(Some(number)) = event {
                    this.written.from = number.to_string();
                    this.changed(cx);
                }
            }),
        ];
        Self {
            name,
            from,
            numbers: Vec::new(),
            _heard: heard,
        }
    }
}

impl CampaignForm {
    /// The number it goes out from.
    pub(super) fn number<'a>(&self, cx: &'a App) -> Option<&'a Number> {
        let mut numbers = numbers(&self.frame, cx).iter();
        numbers.find(|number| number.name == self.written.from)
    }

    pub(super) fn about(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let offered: Vec<String> = numbers(&self.frame, cx)
            .iter()
            .map(|number| number.name.clone())
            .collect();
        let written = (self.written.name.clone(), self.written.from.clone());
        let wrong = self.draft.wrong_name(&written.0);
        let fields = self
            .about
            .get_or_insert_with(|| AboutFields::new(window, cx));
        fields.name.update(cx, |name, cx| {
            if name.text(cx) != written.0 {
                name.set_text(&written.0, cx);
            }
            name.set_bad(!wrong.is_empty(), cx);
        });
        let other = fields.numbers != offered;
        fields.from.update(cx, |from, cx| {
            if other {
                let choices = offered.iter();
                let choices = choices.map(|name| PickChoice::new(name.clone(), name.clone()));
                from.set_choices(choices.collect(), cx);
            }
            if other || from.chosen() != Some(written.1.as_str()) {
                from.set_chosen(Some(written.1.into()), cx);
            }
        });
        fields.numbers = offered;
        let (name, from) = (fields.name.clone(), fields.from.clone());
        form_section(true, cx)
            .child(FormCell::new("Campaign name").mistakes(&wrong).child(name))
            .child(FormCell::new("From").child(from))
    }
}
