//! The button of the title row while the templates show.

use blank_protocol::whatsapp::Problem;
use blank_ui::icons;
use gpui::{AnyElement, App, Context, prelude::*};

use super::list::TemplateList;
use crate::whatsapp::{Place, TemplateStart};

impl TemplateList {
    /// Whether Meta takes no new template now.
    fn takes_none(&self, cx: &App) -> bool {
        let locked = self.standing(cx).is_some_and(|standing| {
            let mut problems = standing.problems.iter();
            problems.any(|problem| matches!(problem, Problem::Locked { .. }))
        });
        locked || self.is_full()
    }

    /// The button for a new template.
    pub(super) fn buttons(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.takes_none(cx);
        let start = TemplateStart::New;
        let form = Place::TemplateForm { start };
        let create = self.frame.opens("create-template", "Create template", form);
        vec![create.icon(icons::PLUS).disabled(off).into_any_element()]
    }
}
