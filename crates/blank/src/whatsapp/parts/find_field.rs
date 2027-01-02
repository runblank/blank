//! The search field over a list.

use std::time::Duration;

use blank_theme::ActiveTheme;
use blank_ui::{TextInput, TextInputEvent, field_box, icons, sizes::CORNER_SMALL};
use gpui::{
    App, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    Render, SharedString, Subscription, Task, Window, div, prelude::*, px, svg,
};

use crate::actions::Dismiss;

/// How long after the last letter the list is read again.
const PAUSE: Duration = Duration::from_millis(250);

/// How narrow a field gets that gives way to what stands beside it.
const LEAST: f32 = 160.0;

/// The box of a search field: a magnifying glass and what is typed.
pub fn find_box(input: &Entity<TextInput>, cx: &App) -> Div {
    field_box(cx)
        .gap(px(7.0))
        .pl(px(8.0))
        .pr(px(4.0))
        .child(
            svg()
                .data(icons::SEARCH)
                .flex_none()
                .size(px(14.0))
                .text_color(cx.theme().colors.soft),
        )
        .child(input.clone())
}

/// What a [`FindField`] tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindEvent {
    /// Other words are searched now: read the first page again. Comes after a short pause.
    Changed,
    /// Enter, Up or Down was pressed in the field.
    Key(FindKey),
}

/// A key that the list under a [`FindField`] may answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindKey {
    Enter,
    Up,
    Down,
}

/// A search field: a magnifying glass, the words, and a cross that clears them.
pub struct FindField {
    input: Entity<TextInput>,
    told: String,
    width: Option<f32>,
    gives_way: bool,
    cross: bool,
    pause: Option<Task<()>>,
    _typed: Subscription,
}

impl FindField {
    /// An empty field that says `placeholder`, as wide as it is given.
    pub fn new(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(window, cx).with_placeholder(placeholder));
        let typed = cx.subscribe(&input, |this, _, event, cx| match event {
            TextInputEvent::Changed => this.typed(cx),
            TextInputEvent::Submitted(_) => {
                this.tell(cx);
                cx.emit(FindEvent::Key(FindKey::Enter));
            }
        });
        Self {
            input,
            told: String::new(),
            width: None,
            gives_way: false,
            cross: true,
            pause: None,
            _typed: typed,
        }
    }

    /// Gives the field a width of its own, such as 252 over a table.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Lets the field get narrower than its width when what stands beside it needs the room.
    pub fn gives_way(mut self) -> Self {
        self.gives_way = true;
        self
    }

    /// Leaves the cross out. Escape still clears the field.
    pub fn without_cross(mut self) -> Self {
        self.cross = false;
        self
    }

    /// Lets Tab reach the field.
    pub fn with_tab_stop(self, cx: &mut Context<Self>) -> Self {
        self.input.update(cx, |input, _| input.set_tab_stop());
        self
    }

    /// Changes the width, such as to 204 while a side panel is open.
    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if self.width != Some(width) {
            self.width = Some(width);
            cx.notify();
        }
    }

    /// The words searched for, without the blanks around them.
    pub fn words<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).text().trim()
    }

    /// Puts `words` in the field without telling the owner.
    pub fn set_words(&mut self, words: &str, cx: &mut Context<Self>) {
        self.told = words.trim().to_string();
        self.pause = None;
        self.input.update(cx, |input, cx| input.set_text(words, cx));
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, |this, cx| this.tell(cx)).ok();
        }));
    }

    /// Tells the owner now when the words are not the ones it was told last.
    fn tell(&mut self, cx: &mut Context<Self>) {
        self.pause = None;
        let words = self.words(cx).to_string();
        if words != self.told {
            self.told = words;
            cx.emit(FindEvent::Changed);
        }
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.clear(cx));
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
        self.tell(cx);
        cx.notify();
    }

    /// Escape clears the field. In an empty one it is for what holds the list.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_empty() {
            cx.propagate();
        } else {
            self.clear(window, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => cx.emit(FindEvent::Key(FindKey::Up)),
            "down" => cx.emit(FindEvent::Key(FindKey::Down)),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl EventEmitter<FindEvent> for FindField {}

impl Focusable for FindField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for FindField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let held = self.input.focus_handle(cx).is_focused(window);
        let cross = self.cross && !self.input.read(cx).is_empty();
        find_box(&self.input, cx)
            .id("find-field")
            .when_some(self.width, |this, width| match self.gives_way {
                true => (this.flex_grow(1.0).flex_shrink_0())
                    .flex_basis(px(width.min(LEAST)))
                    .max_w(px(width)),
                false => this.flex_none().w(px(width)),
            })
            .when(self.width.is_none(), |this| this.w_full())
            .when(held, |this| {
                this.border_color(colors.focus).shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
            })
            .on_action(cx.listener(Self::dismiss))
            .on_key_down(cx.listener(Self::key_down))
            .when(cross, |this| {
                this.child(
                    div()
                        .id("find-clear")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(20.0))
                        .rounded(px(CORNER_SMALL))
                        .cursor_pointer()
                        .hover(move |style| style.bg(colors.fill))
                        .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx)))
                        .child(svg().data(icons::X).size(px(12.0)).text_color(colors.soft)),
                )
            })
    }
}
