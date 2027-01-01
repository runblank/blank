//! The buttons of the title row while the templates show, and the menu under its dots.

use blank_protocol::whatsapp::Problem;
use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use gpui::{AnyElement, App, Context, Entity, Window, div, prelude::*};

use super::list::TemplateList;
use crate::whatsapp::{
    Place, TemplateStart,
    parts::{Menu, MenuChoice},
};

const LIBRARY: &str = "library";
const GROUPS: &str = "groups";
const PICK: &str = "pick";

pub(super) fn menu(window: &mut Window, cx: &mut App) -> Entity<Menu> {
    cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx))
}

impl TemplateList {
    /// Whether Meta takes no new template now.
    fn takes_none(&self, cx: &App) -> bool {
        let locked = self.standing(cx).is_some_and(|standing| {
            let mut problems = standing.problems.iter();
            problems.any(|problem| matches!(problem, Problem::Locked { .. }))
        });
        locked || self.is_full()
    }

    /// The dots with their menu, and the button for a new template.
    pub(super) fn buttons(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.takes_none(cx);
        let more = Button::new("templates-more", "")
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .on_click(cx.listener(move |this, click, window, cx| {
                let lines = vec![
                    MenuChoice::new(LIBRARY, "Library").disabled(off).into(),
                    MenuChoice::new(GROUPS, "Groups").into(),
                    MenuChoice::new(PICK, "Pick several").into(),
                ];
                let menu = &this.menu;
                menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
            }));
        let start = TemplateStart::New;
        let form = Place::TemplateForm { start };
        let create = self.frame.opens("create-template", "Create template", form);
        vec![
            div()
                .relative()
                .child(more)
                .child(self.menu.clone())
                .into_any_element(),
            create.icon(icons::PLUS).disabled(off).into_any_element(),
        ]
    }

    /// Takes a choice of the menu.
    pub(super) fn taken(&mut self, key: &str, cx: &mut Context<Self>) {
        match key {
            LIBRARY => self.frame.open(Place::TemplateLibrary, cx),
            GROUPS => self.frame.open(Place::TemplateGroups, cx),
            _ => self.pick_several(cx),
        }
    }
}
