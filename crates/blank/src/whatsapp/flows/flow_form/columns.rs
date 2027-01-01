//! Where the answers go: into which list, and which question into which of its columns.

use blank_whatsapp::FlowPart;
use gpui::{App, Context, IntoElement, SharedString, Task, Window, prelude::*};

use super::{FlowForm, words::of_part};
use crate::whatsapp::{
    flows::rows::ONLY_IN_CHAT,
    parts::{FormCell, MenuChoice, MenuLine},
};

/// What a question says whose answer is saved in no column.
const NOT_SAVED: &str = "Not saved";

/// What the keys in the menus begin with. What follows is the name of a list or a column.
const LIST: &str = "list:";
const COLUMN: &str = "column:";

/// The columns of the list the answers go to.
#[derive(Default)]
pub struct Columns {
    /// The list they are of.
    of: Option<String>,
    /// The name of each, and what stands above it.
    known: Vec<(String, String)>,
    reading: Option<Task<()>>,
}

impl FlowForm {
    /// Reads the columns of the list the answers go to, when those of another one are known.
    pub(super) fn read_columns(&mut self, cx: &mut Context<Self>) {
        let wanted = self.flow.answers_go_to.as_ref();
        if self.columns.of.as_ref() == wanted {
            return;
        }
        self.columns = Columns::default();
        let Some(store) = self.frame.store().map(|store| store.read(cx)) else {
            return;
        };
        let list = store.lists().iter().find(|list| Some(&list.name) == wanted);
        let Some((read, name)) =
            list.and_then(|list| Some((store.list_page(&list.id, None, 0, 0, cx)?, &list.name)))
        else {
            return;
        };
        self.columns.of = Some(name.clone());
        self.columns.reading = Some(cx.spawn(async move |this, cx| {
            let Ok(page) = read.await else {
                tracing::warn!("the columns of a list could not be read");
                return;
            };
            let named = page.columns.into_iter().map(|column| {
                let label = match column.label.is_empty() {
                    true => column.name.clone(),
                    false => column.label,
                };
                (column.name, label)
            });
            this.update(cx, |this, cx| {
                this.columns.known = named.collect();
                cx.notify();
            })
            .ok();
        }));
    }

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
                this.read_columns(cx);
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

    /// What stands above the column with this name. `None` when the list has no such column.
    fn column_label(&self, column: &str) -> Option<&String> {
        let mut known = self.columns.known.iter();
        known
            .find(|(name, _)| name == column)
            .map(|(_, label)| label)
    }

    /// Where the answer to a question goes, in a few words. `None` while nothing is saved in a
    /// list, and while its columns are not known.
    pub(super) fn goes_to(&self, part: &FlowPart) -> Option<String> {
        self.flow.answers_go_to.as_ref()?;
        let Some(column) = &part.column else {
            return Some(NOT_SAVED.to_string());
        };
        if self.columns.known.is_empty() {
            return Some(column.clone());
        }
        let label = self.column_label(column).cloned();
        Some(label.unwrap_or_else(|| format!("New column: {column}")))
    }

    /// The field that says in which column the answer to a question is saved.
    pub(super) fn column_field(
        &mut self,
        (screen, place): (usize, usize),
        part: &FlowPart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let list = self.flow.answers_go_to.clone()?;
        let at = of_part(screen, place, "column");
        let column = part.column.clone();
        let shown = column.map_or(NOT_SAVED.to_string(), |column| {
            self.column_label(&column).cloned().unwrap_or(column)
        });
        let field = self.choice(
            &at,
            shown.into(),
            move |this, _| this.columns_offered(screen, place),
            move |this, key, cx| {
                let column = key.strip_prefix(COLUMN).map(str::to_string);
                if let Some(part) = this.part_mut(screen, place) {
                    part.column = column;
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        let cell = self.cell(format!("Column in {list}"), &at);
        Some(cell.small().columns(1).child(field))
    }

    fn columns_offered(&self, screen: usize, place: usize) -> Vec<MenuLine> {
        let Some(part) = self.part_of(screen, place) else {
            return Vec::new();
        };
        let chosen = part.column.as_deref();
        let choice = |name: &str, words: String| -> MenuLine {
            let choice = MenuChoice::new(format!("{COLUMN}{name}"), words);
            choice.chosen(Some(name) == chosen).into()
        };
        let known = self.columns.known.iter();
        let mut lines: Vec<MenuLine> = known
            .map(|(name, label)| choice(name, label.clone()))
            .collect();
        if !lines.is_empty() {
            lines.push(MenuLine::Separator);
        }
        let new = match part.ask.trim() {
            "" => "New column",
            ask => ask,
        };
        if self.column_label(new).is_none() {
            lines.push(choice(new, format!("New column: {new}")));
        }
        let none = MenuChoice::new("none", NOT_SAVED).chosen(chosen.is_none());
        lines.push(none.into());
        lines
    }
}
