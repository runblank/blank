//! Picking several templates, to archive or delete them at once.

use std::{collections::HashMap, rc::Rc};

use blank_protocol::whatsapp::{TemplateLine, TemplateState};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, sizes::CORNER_CONTROL};
use gpui::{Context, Div, FontWeight, Pixels, Point, Task, div, prelude::*, px};

use super::list::{TemplateList, key_of};
use crate::whatsapp::{
    TemplateKey,
    parts::{RowTick, Tick, popup_under},
};

/// How many templates Meta takes at once.
const MOST: usize = 100;

/// The templates that are picked, on any page, and how each of them stands.
#[derive(Default)]
pub(super) struct Picking {
    pub(super) picked: HashMap<TemplateKey, TemplateState>,
    /// The question before they are deleted is open.
    pub(super) asks: bool,
    /// Where the press was that closed the question, so that it doesn't open it again.
    pub(super) closed_by: Option<Point<Pixels>>,
    pub(super) doing: Option<Task<()>>,
}

/// Whether a template can be archived or deleted.
fn can_pick(line: &TemplateLine) -> bool {
    !matches!(
        line.state,
        TemplateState::Archived | TemplateState::Disabled
    )
}

/// Whether Meta archives a template that stands like this: only one it has finished with.
pub(super) fn can_archive(state: TemplateState) -> bool {
    matches!(state, TemplateState::Active | TemplateState::Rejected)
}

impl TemplateList {
    /// Begins to pick.
    pub(super) fn pick_several(&mut self, cx: &mut Context<Self>) {
        self.frame.close_side(cx);
        self.picking = Some(Picking::default());
        self.refused = None;
        let list = cx.weak_entity();
        let tick: RowTick = Rc::new(move |row, cx| {
            let list = list.upgrade();
            list.map_or(Tick::Off, |list| list.read(cx).tick(row))
        });
        self.table
            .update(cx, |table, cx| table.set_picks(Some(tick), cx));
        cx.notify();
    }

    /// Ends picking. Nothing is done with what was picked.
    pub(super) fn stop_picking(&mut self, cx: &mut Context<Self>) {
        if self.picking.take().is_some() {
            self.table.update(cx, |table, cx| table.set_picks(None, cx));
            cx.notify();
        }
    }

    /// How the tick box of a row stands.
    pub(super) fn tick(&self, row: usize) -> Tick {
        let line = self.rows.get(row);
        let (Some(picking), Some(line)) = (&self.picking, line) else {
            return Tick::Off;
        };
        match picking.picked.contains_key(&key_of(line)) {
            true => Tick::Ticked,
            false if can_pick(line) => Tick::Empty,
            false => Tick::Off,
        }
    }

    pub(super) fn tick_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let (Some(picking), Some(line)) = (&mut self.picking, self.rows.get(row)) else {
            return;
        };
        let key = key_of(line);
        if picking.picked.remove(&key).is_none() {
            picking.picked.insert(key, line.state);
        }
        cx.notify();
    }

    /// Adds every template of the page to what is picked.
    fn tick_page(&mut self, cx: &mut Context<Self>) {
        if let Some(picking) = &mut self.picking {
            let rows = self.rows.iter().filter(|line| can_pick(line));
            picking
                .picked
                .extend(rows.map(|line| (key_of(line), line.state)));
            cx.notify();
        }
    }

    /// The box over the rows while templates are picked.
    pub(super) fn picking_box(&self, cx: &mut Context<Self>) -> Option<Div> {
        let colors = cx.theme().colors;
        let picking = self.picking.as_ref()?;
        let count = picking.picked.len();
        let off = count == 0 || count > MOST || picking.doing.is_some();
        let can_archive = picking.picked.values().copied().all(can_archive);
        let words = match count {
            0 => "Pick templates".to_string(),
            count => format!("{count} picked"),
        };
        let too_many = (count > MOST).then(|| {
            let words = format!("Meta takes {MOST} at a time.");
            div().text_color(colors.bad).child(words)
        });
        let archive = Button::new("picked-archive", "Archive").plain();
        let delete = Button::new("picked-delete", "Delete").plain();
        let question = picking
            .asks
            .then(|| popup_under(28.0, self.question(count, cx)));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .h(px(44.0))
                .ml(px(26.0))
                .mr(px(20.0))
                .mb(px(10.0))
                .pl(px(14.0))
                .pr(px(8.0))
                .border_1()
                .border_color(colors.edge)
                .rounded(px(CORNER_CONTROL))
                .bg(colors.band)
                .text_body()
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(words),
                )
                .children(too_many)
                .child(
                    archive
                        .disabled(off || !can_archive)
                        .on_click(cx.listener(|this, _, _, cx| this.archive_picked(cx))),
                )
                .child(
                    div()
                        .relative()
                        .child(
                            delete
                                .disabled(off)
                                .on_click(cx.listener(Self::ask_to_delete)),
                        )
                        .children(question),
                )
                .child(
                    Button::new("pick-page", "Pick all on this page")
                        .quiet()
                        .on_click(cx.listener(|this, _, _, cx| this.tick_page(cx))),
                )
                .child(
                    Button::new("pick-done", "Done")
                        .plain()
                        .on_click(cx.listener(|this, _, _, cx| this.stop_picking(cx))),
                ),
        )
    }
}
