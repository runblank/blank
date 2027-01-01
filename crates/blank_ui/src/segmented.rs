use std::cell::RefCell;
use std::rc::Rc;

use blank_theme::ActiveTheme;
use gpui::{
    App, BorderStyle, Bounds, ClickEvent, Context, Corners, Edges, Element, ElementId,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId, IntoElement,
    KeyDownEvent, LayoutId, Pixels, Render, SharedString, Window, canvas, div, point, prelude::*,
    px, quad, size, svg, transparent_black,
};

use crate::motion::GlideValue;
use crate::sizes::{CONTROL_HEIGHT, CORNER_CONTROL};
use crate::{PickChoice, TextStyles, TooltipExt};

/// The height of a control in a form with sections: its words have the room of a field.
const TALL_HEIGHT: f32 = 32.0;

/// Where the chosen ground of a segmented control stands and how wide it is.
struct GroundState {
    x: GlideValue,
    width: GlideValue,
    chosen: Option<usize>,
    viewport_width: f32,
    viewport_height: f32,
}

/// Paints the chosen ground behind the words, moving it from the last choice to the
/// new one. It measures the words while laying them out so the ground lands exactly.
struct ChoiceGround<E> {
    id: ElementId,
    child: Option<E>,
    chosen: Option<usize>,
    snap_change: bool,
    color: Hsla,
    geometry: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
}

impl<E: IntoElement + 'static> Element for ChoiceGround<E> {
    type RequestLayoutState = Option<gpui::AnyElement>;
    type PrepaintState = (Option<gpui::AnyElement>, Option<Bounds<Pixels>>);

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut child = self
            .child
            .take()
            .expect("a choice ground is laid out once")
            .into_any_element();
        let layout_id = child.request_layout(window, cx);
        (layout_id, Some(child))
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let global_id = global_id.expect("a choice ground always has an id");
        let mut child = child.take().expect("a choice ground is laid out once");
        let _ = child.prepaint(window, cx);
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let viewport = window.viewport_size();
        let viewport_width = viewport.width.as_f32();
        let viewport_height = viewport.height.as_f32();
        let geometry = self.geometry.borrow();
        let target = self
            .chosen
            .and_then(|index| geometry.get(index).copied().flatten());
        let marker = window.with_element_state::<GroundState, _>(global_id, |state, window| {
            let fresh = state.is_none();
            let mut state = state.unwrap_or_else(|| GroundState {
                x: GlideValue::new(0.0),
                width: GlideValue::new(0.0),
                chosen: None,
                viewport_width,
                viewport_height,
            });
            let resized =
                state.viewport_width != viewport_width || state.viewport_height != viewport_height;
            state.viewport_width = viewport_width;
            state.viewport_height = viewport_height;
            let changed = state.chosen != self.chosen;
            let snap = fresh || resized || reduce || (changed && self.snap_change);
            let mut moving = false;
            let marker = match target {
                Some(place) => {
                    let target_x = f32::from(place.left());
                    let target_width = f32::from(place.size.width);
                    if snap {
                        state.x.snap(target_x, now);
                        state.width.snap(target_width, now);
                    } else {
                        moving |= state.x.set(target_x, now, reduce);
                        moving |= state.width.set(target_width, now, reduce);
                    }
                    state.chosen = self.chosen;
                    if moving {
                        window.request_animation_frame();
                    }
                    Some(Bounds::new(
                        point(px(state.x.value()), bounds.top()),
                        size(px(state.width.value()), bounds.size.height),
                    ))
                }
                None => {
                    state.x.snap(0.0, now);
                    state.width.snap(0.0, now);
                    state.chosen = None;
                    None
                }
            };
            (marker, state)
        });
        (Some(child), marker)
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut Self::RequestLayoutState,
        (child_element, marker): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(marker) = marker
            && f32::from(marker.size.width) > 0.0
        {
            window.paint_quad(quad(
                *marker,
                Corners::all(px(0.0)),
                self.color,
                Edges::<Pixels>::default(),
                transparent_black(),
                BorderStyle::default(),
            ));
        }
        if let Some(element) = child_element.as_mut() {
            element.paint(window, cx);
        }
    }
}

/// Events emitted by a [`Segmented`].
#[derive(Clone, PartialEq, Eq)]
pub enum SegmentedEvent {
    /// A person clicked a word. Carries its key.
    Picked(SharedString),
}

/// A row of words in one box, one of them chosen. A GPUI entity: create it with
/// `cx.new(|cx| Segmented::new(cx).with_choices(choices).with_chosen("month"))`.
pub struct Segmented {
    focus_handle: FocusHandle,
    choices: Vec<PickChoice>,
    selected: Option<SharedString>,
    full: bool,
    small: bool,
    /// The icons in front of choices' words, by choice key.
    icons: Vec<(SharedString, &'static [u8])>,
    /// The quiet counts behind choices' words, by choice key.
    counts: Vec<(SharedString, SharedString)>,
    /// The choices that can't be picked, by key.
    off: Vec<SharedString>,
    /// Whether it looks like a field: on the ground of one, with every word in ink.
    field: bool,
    /// Whether it is as high as the fields of a form with sections.
    tall: bool,
    /// Whether the choices show only their icons, with their words as tooltips.
    icon_only: bool,
    /// Whether the next change of choice should glide rather than snap.
    animate_choice: bool,
}

impl Segmented {
    /// Creates an empty segmented control with nothing chosen.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            choices: Vec::new(),
            selected: None,
            full: false,
            small: false,
            icons: Vec::new(),
            counts: Vec::new(),
            off: Vec::new(),
            field: false,
            tall: false,
            icon_only: false,
            animate_choice: false,
        }
    }

    /// Builder: the words shown in the row.
    pub fn with_choices(mut self, choices: Vec<PickChoice>) -> Self {
        self.choices = choices;
        self
    }

    /// Builder: the key of the chosen word.
    pub fn with_chosen(mut self, key: impl Into<SharedString>) -> Self {
        self.selected = Some(key.into());
        self
    }

    /// Builder: fills the width it is given, with the words taking equal shares.
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }

    /// Builder: makes the control smaller, 24 px high with meta text.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Builder: puts an icon in front of the word of the choice with `key`.
    pub fn with_icon(mut self, key: impl Into<SharedString>, icon: &'static [u8]) -> Self {
        let key = key.into();
        self.icons.retain(|(known, _)| known != &key);
        self.icons.push((key, icon));
        self
    }

    /// Builder: makes it look like a field, for the line over a list and for a form: on the
    /// ground of a field, with every word in ink and the icon of the chosen one in blue.
    pub fn like_field(mut self) -> Self {
        self.field = true;
        self
    }

    /// Builder: makes the control 32 px high, for a form with sections.
    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    /// Writes a quiet count behind the word of the choice with `key`, or takes it away.
    pub fn set_count(
        &mut self,
        key: impl Into<SharedString>,
        count: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let key = key.into();
        self.counts.retain(|(known, _)| known != &key);
        self.counts.extend(count.map(|count| (key, count)));
        cx.notify();
    }

    /// Lets nobody pick the choices with these keys. The chosen one stays chosen.
    pub fn set_off(&mut self, keys: Vec<SharedString>, cx: &mut Context<Self>) {
        if self.off != keys {
            self.off = keys;
            cx.notify();
        }
    }

    /// Builder: shows only the icons, with each choice's word in a tooltip.
    pub fn icon_only(mut self, icon_only: bool) -> Self {
        self.icon_only = icon_only;
        self
    }

    /// Shows or hides the words, showing only the icons and their tooltips.
    pub fn set_icon_only(&mut self, icon_only: bool, cx: &mut Context<Self>) {
        if self.icon_only != icon_only {
            self.icon_only = icon_only;
            cx.notify();
        }
    }

    /// The key of the chosen word, if one is chosen.
    pub fn chosen(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Gives the control new words.
    pub fn set_choices(&mut self, choices: Vec<PickChoice>, cx: &mut Context<Self>) {
        if self.choices != choices {
            self.choices = choices;
            cx.notify();
        }
    }

    /// Shows a new chosen word without telling anyone it was picked.
    pub fn set_chosen(&mut self, chosen: Option<SharedString>, cx: &mut Context<Self>) {
        if self.selected != chosen {
            self.selected = chosen;
            self.animate_choice = false;
            cx.notify();
        }
    }

    /// Chooses the word and tells the caller it was clicked.
    fn pick(&mut self, key: SharedString, eases: bool, cx: &mut Context<Self>) {
        if self.off.contains(&key) {
            return;
        }
        self.selected = Some(key.clone());
        self.animate_choice = eases;
        cx.emit(SegmentedEvent::Picked(key));
        cx.notify();
    }

    /// Moves the choice one word left or right and tells the caller when it changes.
    fn move_choice(&mut self, left: bool, cx: &mut Context<Self>) {
        if self.choices.is_empty() {
            return;
        }
        let current = self
            .selected
            .as_ref()
            .and_then(|key| self.choices.iter().position(|choice| &choice.key == key));
        let next = match (current, left) {
            (Some(index), true) => index.saturating_sub(1),
            (Some(index), false) => (index + 1).min(self.choices.len() - 1),
            (None, true) => self.choices.len() - 1,
            (None, false) => 0,
        };
        if current == Some(next) {
            return;
        }
        let key = self.choices[next].key.clone();
        self.pick(key, false, cx);
    }

    /// Left and right move the choice while the control holds the keyboard.
    fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let left = match key {
            "left" => true,
            "right" => false,
            _ => return,
        };
        let modifiers = &event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt {
            return;
        }
        self.move_choice(left, cx);
        cx.stop_propagation();
    }
}

impl Render for Segmented {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let entity = cx.entity_id();
        let focused = self.focus_handle.is_focused(window);
        let small = self.small;
        let animate = std::mem::take(&mut self.animate_choice);
        let geometry: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>> =
            Rc::new(RefCell::new(vec![None; self.choices.len()]));
        let chosen_index = self
            .selected
            .as_deref()
            .and_then(|key| self.choices.iter().position(|c| c.key == key));

        let words = self
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let chosen = self.selected.as_deref() == Some(choice.key.as_ref());
                let off = !chosen && self.off.contains(&choice.key);
                let color = match (off, chosen || self.field) {
                    (true, _) => colors.off,
                    (false, true) => colors.ink,
                    (false, false) => colors.soft,
                };
                let icon_color = match (self.field, chosen) {
                    (true, true) => colors.wait,
                    (true, false) => colors.soft,
                    (false, _) => color,
                };
                let count = self
                    .counts
                    .iter()
                    .find(|(key, _)| key == &choice.key)
                    .map(|(_, count)| count.clone());
                let icon = self
                    .icons
                    .iter()
                    .find(|(key, _)| key == &choice.key)
                    .map(|(_, icon)| *icon);
                let show_word = !(self.icon_only && icon.is_some());
                let key = choice.key.clone();
                let cells = geometry.clone();
                let mut word = div()
                    .id(ElementId::from((
                        ElementId::from(("segmented", entity)),
                        index.to_string(),
                    )))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h_full()
                    .when(self.full, |this| this.flex_1().px(px(0.0)))
                    .when(!self.full, |this| this.flex_none().px(px(11.0)))
                    .when(icon.is_some(), |this| this.gap(px(6.0)))
                    .when(index > 0, |this| {
                        this.border_l_1().border_color(colors.edge)
                    })
                    .when(small, |this| this.text_meta())
                    .when(!small, |this| this.text_button())
                    .text_color(color)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.pick(key.clone(), true, cx);
                    }))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                cells.borrow_mut()[index] = Some(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    );
                if let Some(icon) = icon {
                    word = word.child(
                        svg()
                            .data(icon)
                            .flex_none()
                            .size(px(14.0))
                            .text_color(icon_color),
                    );
                }
                if show_word {
                    word = word.child(choice.label.clone());
                } else if !choice.label.is_empty() {
                    word = word.with_tooltip(choice.label.clone());
                }
                word = word.children(count.map(|count| {
                    div()
                        .ml(px(if icon.is_some() { 6.0 } else { 12.0 }))
                        .text_color(colors.soft)
                        .child(count)
                }));
                if !chosen && !off {
                    word = word.hover(move |style| style.bg(colors.btn_over));
                }
                word
            })
            .collect::<Vec<_>>();
        let inner = div()
            .flex()
            .items_center()
            .h_full()
            .when(self.full, |this| this.w_full())
            .children(words);
        let track = div()
            .h(match (small, self.tall) {
                (true, _) => px(24.0),
                (false, true) => px(TALL_HEIGHT),
                (false, false) => px(CONTROL_HEIGHT),
            })
            .when(self.field, |this| this.bg(colors.field))
            .when(self.full, |this| this.w_full())
            .when(!self.full, |this| this.w_auto())
            .border_1()
            .border_color(colors.edge)
            .rounded(px(CORNER_CONTROL))
            .overflow_hidden()
            .child(ChoiceGround {
                id: ElementId::from(("segmented-ground", entity)),
                child: Some(inner),
                chosen: chosen_index,
                snap_change: !animate,
                color: colors.pick,
                geometry,
            });

        let mut root = div()
            .id(("segmented", entity))
            .relative()
            .flex()
            .items_center()
            .when(self.full, |this| this.w_full())
            .when(!self.full, |this| this.w_auto().self_start())
            .key_context("Segmented")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .child(track);
        if focused {
            root = root.child(
                div()
                    .absolute()
                    .top(px(-4.0))
                    .left(px(-4.0))
                    .right(px(-4.0))
                    .bottom(px(-4.0))
                    .rounded(px(CORNER_CONTROL + 4.0))
                    .border_2()
                    .border_color(colors.focus),
            );
        }
        root
    }
}

impl Focusable for Segmented {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<SegmentedEvent> for Segmented {}
