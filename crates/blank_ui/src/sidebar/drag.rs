//! Moving a list or page to another place in the sidebar with the mouse.

use blank_theme::ActiveTheme;
use gpui::{
    AnyElement, App, AppContext, BoxShadow, Context, CursorStyle, Div, Entity, FontWeight,
    IntoElement, Pixels, Point, Render, SharedString, Stateful, Window, div, point, prelude::*, px,
};

use super::{ROW, SIDE, Sidebar, SidebarEvent, SidebarRow};
use crate::sizes::{CORNER_CONTROL, CORNER_MARK};
use crate::{TextStyles, UI_FONT, ui_font_features};

/// How wide the row is that follows the pointer.
const HELD_WIDTH: f32 = 184.0;
/// How near the end of the lists the pointer lets them scroll, and how far in one frame.
const EDGE: f32 = 24.0;
const EDGE_STEP: f32 = 4.0;

/// The row that is held, as it follows the pointer.
#[derive(Clone)]
struct HeldRow(SidebarRow);

/// A place between two rows that a row can go to.
pub(super) struct Slot {
    /// How far down it is.
    pub(super) y: f32,
    pub(super) group: Option<SharedString>,
    /// The row that comes after it, if there is one in the group.
    pub(super) before: Option<SharedString>,
    /// Whether the held row stands right there.
    pub(super) own: bool,
}

/// What is known of a row while it is held.
pub(super) struct Held {
    pub(super) key: SharedString,
    pointer: Point<Pixels>,
}

impl Render for HeldRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let name = div().flex_1().min_w_0().truncate();
        let count = self.0.count.clone();
        div()
            .flex()
            .items_center()
            .gap(px(SIDE))
            .w(px(HELD_WIDTH))
            .h(px(ROW))
            .px(px(SIDE))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.raise)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(8.0), colors.shade).blur_radius(px(22.0)),
            ])
            .font_family(UI_FONT)
            .font_features(ui_font_features())
            .text_strong()
            .text_color(colors.ink)
            .child(name.child(self.0.name.clone()))
            .children(count.map(|count| {
                let count = div().flex_none().text_meta().child(count);
                count
                    .font_weight(FontWeight::NORMAL)
                    .text_color(colors.soft)
            }))
    }
}

impl Sidebar {
    /// Lets a row be dragged, when this person may move it.
    pub(super) fn draggable(
        &self,
        drawn: Stateful<Div>,
        row: &SidebarRow,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !self.content.movable {
            return drawn;
        }
        let held = self.held.as_ref().is_some_and(|held| held.key == row.key);
        let sidebar = cx.entity().downgrade();
        drawn.when(held, |this| this.opacity(0.4)).on_drag(
            HeldRow(row.clone()),
            move |row, _, window, cx| {
                let pointer = window.mouse_position();
                let key = row.0.key.clone();
                sidebar
                    .update(cx, |this, cx| {
                        this.held = Some(Held { key, pointer });
                        cx.notify();
                    })
                    .ok();
                window.defer(cx, |window, cx| {
                    cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
                });
                let row: Entity<HeldRow> = App::new(cx, |_| row.clone());
                row
            },
        )
    }

    /// The lists and pages as what a held row can be dropped on.
    pub(super) fn droppable(&self, groups: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.content.movable {
            return groups;
        }
        groups
            .on_drag_move::<HeldRow>(cx.listener(|this, event, _, cx| {
                let event: &gpui::DragMoveEvent<HeldRow> = event;
                if let Some(held) = this.held.as_mut() {
                    held.pointer = event.event.position;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, _: &HeldRow, _, cx| {
                let slot = this
                    .slot()
                    .map(|slot| (slot.group.clone(), slot.before.clone()));
                let held = this.held.take();
                cx.notify();
                if let Some((held, (group, before))) = held.zip(slot) {
                    let what = held.key;
                    cx.emit(SidebarEvent::Moved {
                        what,
                        group,
                        before,
                    });
                }
            }))
    }

    /// Where the held row goes when it is let go now.
    fn slot(&self) -> Option<&Slot> {
        let held = self.held.as_ref()?;
        let room = self.scroll.bounds();
        if !room.contains(&held.pointer) {
            return None;
        }
        let y = (held.pointer.y - room.top() - self.scroll.offset().y).as_f32();
        let far = |slot: &Slot| (slot.y - y).abs();
        let near = self
            .slots
            .iter()
            .min_by(|one, other| far(one).total_cmp(&far(other)));
        near.filter(|slot| !slot.own)
    }

    /// Forgets the held row when the mouse let it go somewhere else. Comes before the rows
    /// are drawn, so that it is not drawn pale any more.
    pub(super) fn forget_lost(&mut self, cx: &App) {
        if !cx.has_active_drag() {
            self.held = None;
        }
    }

    /// The line where the held row goes. The lists follow the pointer at their ends.
    pub(super) fn drop_line(&mut self, window: &Window, cx: &App) -> Option<AnyElement> {
        let pointer = self.held.as_ref()?.pointer;
        let room = self.scroll.bounds();
        if room.contains(&pointer) {
            let most = self.scroll.max_offset().y;
            let at = self.scroll.offset().y;
            let to = if pointer.y < room.top() + px(EDGE) {
                (at + px(EDGE_STEP)).min(px(0.0))
            } else if pointer.y > room.bottom() - px(EDGE) {
                (at - px(EDGE_STEP)).max(-most)
            } else {
                at
            };
            if to != at {
                self.scroll.set_offset(point(px(0.0), to));
                window.request_animation_frame();
            }
        }
        let line = div()
            .absolute()
            .top(px(self.slot()?.y - 1.0))
            .left(px(2.0 * SIDE))
            .right(px(2.0 * SIDE))
            .h(px(2.0))
            .rounded(px(CORNER_MARK))
            .bg(cx.theme().colors.main);
        Some(line.into_any_element())
    }

    /// Puts a held row back. Returns whether there was one.
    pub fn stop_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = self.held.take().is_some();
        if held {
            cx.stop_active_drag(window);
            cx.notify();
        }
        held
    }
}
