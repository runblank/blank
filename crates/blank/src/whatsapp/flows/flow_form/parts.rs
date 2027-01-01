//! What stands on the open screen: its parts one under the other. Each can be opened, and
//! moved by its handle.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTROL};
use blank_whatsapp::{FlowPart, FlowPartKind};
use gpui::{
    AnyElement, App, BoxShadow, Context, Div, DragMoveEvent, FocusHandle, FontWeight, IntoElement,
    KeyDownEvent, Pixels, Render, Stateful, Window, div, prelude::*, px, svg,
};

use super::{FlowForm, add::kind_name, words::of_part};

/// How high a closed part is, how wide its handle, and the room for what kind it is.
const HEAD: f32 = 36.0;
const HANDLE: (f32, f32) = (28.0, 34.0);
const KIND_WIDTH: f32 = 98.0;
/// How wide the words get that say where the answer goes.
const WIDEST_COLUMN: f32 = 210.0;

/// A part that is being moved with the pointer, and the place it would get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dragged {
    from: usize,
    to: usize,
}

/// What the pointer carries then.
#[derive(Clone)]
struct PartDrag;

/// Nothing is drawn at the pointer: the parts show themselves what will happen.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl FlowForm {
    pub(super) fn part_of(&self, screen: usize, place: usize) -> Option<&FlowPart> {
        self.flow.screens.get(screen)?.parts.get(place)
    }

    pub(super) fn part_mut(&mut self, screen: usize, place: usize) -> Option<&mut FlowPart> {
        self.flow.screens.get_mut(screen)?.parts.get_mut(place)
    }

    /// How many parts the open screen has.
    pub(super) fn part_count(&self) -> usize {
        let open = self.flow.screens.get(self.screen);
        open.map_or(0, |screen| screen.parts.len())
    }

    /// All parts of the open screen, and the button that adds one.
    pub(super) fn parts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if !cx.has_active_drag() {
            self.dragged = None;
        }
        let blocks: Vec<Div> = (0..self.part_count())
            .filter_map(|place| self.part_block(place, window, cx))
            .collect();
        let add = self.add_button(window, cx);
        div()
            .flex()
            .flex_col()
            .items_start()
            .children(blocks)
            .child(add)
    }

    fn part_block(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let screen = self.screen;
        let part = self.part_of(screen, place)?.clone();
        let open = self.part == Some(place);
        let body = open.then(|| self.part_body((screen, place), &part, window, cx));
        let colors = cx.theme().colors;
        let at = of_part(screen, place, "");
        let mut warned = self.warned.iter().filter_map(|one| one.at.as_ref());
        let line = match (
            self.mistakes.is_bad_in(&at),
            warned.any(|warned| warned.starts_with(&at)),
        ) {
            (true, _) => colors.bad,
            (false, true) => colors.note_line,
            (false, false) => colors.edge,
        };
        let dragged = self.dragged.filter(|dragged| dragged.from != dragged.to);
        let gets_it = dragged.is_some_and(|dragged| dragged.to == place);
        let moves = self.dragged.is_some_and(|dragged| dragged.from == place);
        let halo = BoxShadow::new(px(0.0), px(0.0), colors.main).spread_radius(px(1.0));
        let block = div()
            .relative()
            .flex_none()
            .w_full()
            .mb(px(8.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(if gets_it { colors.main } else { line })
            .bg(colors.field)
            .when(gets_it, |this| this.shadow(vec![halo]))
            .when(moves, |this| this.opacity(0.55))
            .child(self.place_mark(&at))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(HEAD))
                    .child(self.handle(place, cx))
                    .child(self.head(place, &part, open, cx)),
            )
            .children(body);
        Some(block)
    }

    /// What kind it is, what it says and where the answer goes. A click opens or closes it.
    fn head(
        &self,
        place: usize,
        part: &FlowPart,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let says = match part.kind {
            FlowPartKind::Image => self.picture_name((self.screen, place)).unwrap_or_default(),
            _ => part.ask.clone(),
        };
        let goes_to = part.kind.rule().asks.then(|| self.goes_to(part)).flatten();
        let arrow = match open {
            true => icons::CHEVRON_UP,
            false => icons::CHEVRON_DOWN,
        };
        div()
            .id(("part-head", place))
            .flex()
            .flex_1()
            .items_center()
            .gap(px(12.0))
            .h(px(HANDLE.1))
            .min_w_0()
            .pr(px(11.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.part = (this.part != Some(place)).then_some(place);
                cx.notify();
            }))
            .child(
                div()
                    .flex_none()
                    .w(px(KIND_WIDTH))
                    .text_color(colors.soft)
                    .child(kind_name(part.kind)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(says.replace('\n', " ")),
            )
            .children(goes_to.map(|words| {
                div()
                    .flex_none()
                    .max_w(px(WIDEST_COLUMN))
                    .truncate()
                    .text_color(colors.soft)
                    .child(words)
            }))
            .child(
                svg()
                    .data(arrow)
                    .flex_none()
                    .size(px(14.0))
                    .text_color(colors.soft),
            )
    }

    /// The handle a part is moved by: with the pointer, or with the arrow keys.
    fn handle(&mut self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let focus = self.handle_focus(place, cx);
        let this = cx.weak_entity();
        div()
            .id(("part-handle", place))
            .track_focus(&focus)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(HANDLE.0))
            .h(px(HANDLE.1))
            .cursor_grab()
            .group("handle")
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let to = match event.keystroke.key.as_str() {
                    "up" => place.checked_sub(1),
                    "down" => Some(place + 1).filter(|to| *to < this.part_count()),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(to) = to {
                    this.move_part(place, to, cx);
                    let focus = this.handle_focus(to, cx);
                    window.focus(&focus, cx);
                }
            }))
            .on_drag(PartDrag, move |_, _, _, cx| {
                let dragged = Dragged {
                    from: place,
                    to: place,
                };
                let begun = this.update(cx, |this, cx| {
                    this.dragged = Some(dragged);
                    cx.notify();
                });
                begun.ok();
                cx.new(|_| NoGhost)
            })
            .child(
                svg()
                    .data(icons::GRIP_VERTICAL)
                    .size(px(14.0))
                    .text_color(colors.mark)
                    .group_hover("handle", move |style| style.text_color(colors.soft)),
            )
            .into_any_element()
    }

    fn handle_focus(&mut self, place: usize, cx: &mut App) -> FocusHandle {
        while self.handles.len() <= place {
            self.handles.push(cx.focus_handle().tab_stop(true));
        }
        self.handles[place].clone()
    }

    /// Lets a part that is dragged over `form` find its place there.
    pub(super) fn takes_drags(&self, form: Div, cx: &mut Context<Self>) -> Div {
        form.on_drag_move(cx.listener(|this, event: &DragMoveEvent<PartDrag>, _, cx| {
            this.drag_to(event.event.position.y, cx);
        }))
        .on_drop(cx.listener(|this, _: &PartDrag, _, cx| {
            let Some(dragged) = this.dragged.take() else {
                return;
            };
            this.move_part(dragged.from, dragged.to, cx);
            cx.notify();
        }))
    }

    /// The part would go where the pointer is: to the last one whose middle is over it.
    fn drag_to(&mut self, down: Pixels, cx: &mut Context<Self>) {
        let passed = |place: &usize| {
            let at = of_part(self.screen, *place, "");
            self.place(&at).is_some_and(|block| down > block.center().y)
        };
        let to = (0..self.part_count()).rev().find(passed).unwrap_or(0);
        if let Some(dragged) = &mut self.dragged
            && dragged.to != to
        {
            dragged.to = to;
            cx.notify();
        }
    }

    fn move_part(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Some(screen) = self.flow.screens.get_mut(self.screen) else {
            return;
        };
        if from == to || from.max(to) >= screen.parts.len() {
            return;
        }
        let part = screen.parts.remove(from);
        screen.parts.insert(to, part);
        self.part = None;
        self.parts_moved(cx);
    }

    pub(super) fn remove_part(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(screen) = self.flow.screens.get_mut(self.screen)
            && place < screen.parts.len()
        {
            screen.parts.remove(place);
            self.part = None;
            self.parts_moved(cx);
        }
    }

    /// Other parts stand in the places now.
    fn parts_moved(&mut self, cx: &mut Context<Self>) {
        self.mistakes
            .forget(&format!("screens.{}.parts.", self.screen));
        self.pictures.forget_wrong();
        self.forget_parts();
        self.changed(cx);
    }
}
