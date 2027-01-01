//! Where the answers go.

use gpui::{App, Context, SharedString, Window, prelude::*};

use super::FlowForm;
use crate::whatsapp::{
    flows::rows::ONLY_IN_CHAT,
    parts::{FormCell, MenuChoice, MenuLine},
};

/// What the keys of the lists in the menu begin with. What follows is the name of the list.
const LIST: &str = "list:";

impl FlowForm {
    /// The field that says in which list the answers are saved.
    pub(super) fn save_in(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        let at = "answers_go_to";
        let shown = self.flow.answers_go_to.clone();
        let field = self.choice(
            at,
            shown.map_or(ONLY_IN_CHAT.into(), SharedString::from),
            Self::lists_offered,
            |this, key, cx| {
                this.flow.answers_go_to = key.strip_prefix(LIST).map(str::to_string);
                this.changed(cx);
            },
            window,
            cx,
        );
        self.cell("Save answers in", at).child(field)
    }

    fn lists_offered(&self, cx: &App) -> Vec<MenuLine> {
        let chosen = self.flow.answers_go_to.as_ref();
        let store = self.frame.store().map(|store| store.read(cx));
        let lists = store.iter().flat_map(|store| store.lists());
        let mut lines: Vec<MenuLine> = lists
            .map(|list| {
                let choice = MenuChoice::new(format!("{LIST}{}", list.name), list.name.clone());
                choice.chosen(Some(&list.name) == chosen).into()
            })
            .collect();
        if !lines.is_empty() {
            lines.push(MenuLine::Separator);
        }
        lines.push(
            MenuChoice::new("chat", ONLY_IN_CHAT)
                .chosen(chosen.is_none())
                .into(),
        );
        lines
    }
}
