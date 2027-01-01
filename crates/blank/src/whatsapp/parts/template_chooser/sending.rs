//! The values of a template that is sent right away, and what stands in the way of it.

use std::{collections::BTreeMap, rc::Rc};

use blank_whatsapp::{Refusal, Template};
use gpui::{App, Context, Window};

use super::{TemplateChooser, greet, slots::at_its_field, template_slots, wrong_values};

/// Says what stands in the way of sending a template with these values. A no that belongs to
/// no value stands in a notice over them, any other one under its value.
pub type Judge = Rc<dyn Fn(&Template, &BTreeMap<String, String>, &App) -> Vec<Refusal>>;

/// To whom a template is sent, and from where.
#[derive(Clone, Default)]
pub struct SendingTo {
    /// The names of the numbers it can come from, and the one that is set at first.
    pub numbers: Vec<String>,
    pub from: String,
    /// The first name of the person who gets it, when it is one person.
    pub person: Option<String>,
    /// What the fields of the template that is chosen at first hold then, by their keys.
    pub values: BTreeMap<String, String>,
    pub judge: Option<Judge>,
}

impl TemplateChooser {
    /// Shows the whole template that was read, with a field for each of its values. They are
    /// empty, apart from what is known of the person and of the template chosen at first.
    pub(super) fn opened(
        &mut self,
        template: Option<Template>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut slots = Vec::new();
        self.touched.clear();
        if let (Some(template), Some(sending)) = (&template, &self.why.sending) {
            slots = template_slots(template);
            if let Some(name) = &sending.person {
                greet(&mut slots, template, name);
            }
            if self.chosen.is_some() && self.chosen == self.why.chosen {
                for slot in &mut slots {
                    if let Some(value) = sending.values.get(&slot.key) {
                        slot.sample = value.clone();
                        // Somebody else filled it in, so what is wrong with it is said at once.
                        self.touched.insert(slot.key.clone());
                    }
                }
            }
        }
        self.values
            .update(cx, |values, cx| values.start(slots, window, cx));
        self.open = template;
        self.check(cx);
    }

    /// Looks again at what stands in the way, such as after something became known about the
    /// person.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        self.refused.clear();
        if let (Some(template), Some(sending)) = (&self.open, &self.why.sending) {
            let values = self.values.read(cx).values(cx);
            self.refused = wrong_values(template, &values);
            if let Some(judge) = &sending.judge {
                let judged = judge(template, &values, cx).into_iter();
                let slots = template_slots(template);
                let judged = judged.map(|refusal| at_its_field(refusal, &slots));
                let judged: Vec<Refusal> = judged.collect();
                let at = judged.iter().filter_map(|refusal| refusal.at.clone());
                self.touched.extend(at);
                self.refused.extend(judged);
            }
        }
        // Nobody expects a field that may stay empty to stand in the way, so it says so at once.
        let slots = self.open.as_ref().map(template_slots).unwrap_or_default();
        let optional = |at: &String| slots.iter().any(|slot| slot.optional && slot.key == *at);
        let refused = self.refused.iter();
        let said = refused.filter(|refusal| {
            let at = refusal.at.as_ref();
            at.is_some_and(|at| self.touched.contains(at) || optional(at))
        });
        let said: Vec<Refusal> = said.cloned().collect();
        self.values
            .update(cx, |values, cx| values.set_mistakes(said, cx));
        cx.notify();
    }
}
