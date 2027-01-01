//! A text field of one line for a form: with a counter, its red mark, and what may stand in it
//! beside the text.

use blank_theme::ActiveTheme;
use blank_ui::{TextInput, TextInputEvent, TextStyles, icons, sizes::CORNER_SMALL};
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Render,
    SharedString, Stateful, Subscription, Task, Window, div, prelude::*, px, svg,
};

use super::form_frame::{FieldLook, FormFieldEvent, TYPING_PAUSE, form_count, form_frame};

/// How high a field is, and one within a line of text.
const HEIGHT: f32 = 30.0;
const LOW: f32 = 26.0;

/// A text field of one line, as wide as its cell.
pub struct FormText {
    input: Entity<TextInput>,
    max: Option<usize>,
    look: FieldLook,
    variable: Option<bool>,
    before: Option<SharedString>,
    /// What every text in the field starts with, such as the slash of a command or the sign of
    /// a currency.
    start: Option<SharedString>,
    /// The room between that and the text.
    start_room: f32,
    in_dialog: bool,
    height: f32,
    /// The counter shows only while somebody types in the field.
    quiet_count: bool,
    cross: bool,
    pause: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl FormText {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_input(window, cx, |input| input)
    }

    /// A field that holds at most `max` characters and counts them.
    pub fn counted(max: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_input(window, cx, |input| input.with_max_length(max)).count_to(max)
    }

    /// A field whose text input is set up in its own way, such as one that changes letters as
    /// they are typed.
    pub fn with_input(
        window: &mut Window,
        cx: &mut Context<Self>,
        set_up: impl FnOnce(TextInput) -> TextInput,
    ) -> Self {
        let input = cx.new(|cx| set_up(TextInput::new(window, cx).with_tab_stop()));
        let typed = cx.subscribe(&input, |this, _, event, cx| {
            if *event == TextInputEvent::Changed {
                this.typed(cx);
            }
        });
        let left = cx.on_blur(&input.focus_handle(cx), window, |this, _, cx| {
            this.pause = None;
            cx.emit(FormFieldEvent::Left);
            cx.notify();
        });
        Self {
            input,
            max: None,
            look: FieldLook::default(),
            variable: None,
            before: None,
            start: None,
            start_room: 4.0,
            in_dialog: false,
            height: HEIGHT,
            quiet_count: false,
            cross: false,
            pause: None,
            _heard: [typed, left],
        }
    }

    /// Shows the count against this many characters.
    pub fn count_to(mut self, max: usize) -> Self {
        self.max = Some(max);
        self
    }

    /// Writes the counter as the dialogs do, a little larger.
    pub fn in_dialog(mut self) -> Self {
        self.in_dialog = true;
        self
    }

    /// Stands within a line of text.
    pub fn within_a_line(mut self) -> Self {
        self.height = LOW;
        self
    }

    /// Is as high as the other fields of its page.
    pub fn high(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Shows the counter only while somebody types in the field.
    pub fn with_quiet_count(mut self) -> Self {
        self.quiet_count = true;
        self
    }

    /// Shows `start` quietly in front of the text, which is without it.
    pub fn starts_with(mut self, start: impl Into<SharedString>) -> Self {
        self.start = Some(start.into());
        self
    }

    /// Writes the start as part of the text, such as the @ of a username.
    pub fn with_joined_start(mut self) -> Self {
        self.start_room = 1.0;
        self
    }

    /// Shows another start, such as once the currency is known. An empty one shows nothing.
    pub fn set_start(&mut self, start: impl Into<SharedString>, cx: &mut Context<Self>) {
        let start = Some(start.into()).filter(|start| !start.is_empty());
        if self.start != start {
            self.start = start;
            cx.notify();
        }
    }

    /// Has "Add variable" at its right.
    pub fn with_variable(mut self) -> Self {
        self.variable = Some(true);
        self
    }

    /// What takes the typing in the field. It tells when Enter is pressed.
    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub fn text<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).text()
    }

    /// Puts `text` in. Tells the owner only when it is another text.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    /// Types `text` where the caret is, and holds the field.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.insert(text, window, cx));
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Marks the field red.
    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        if self.look.bad != bad {
            self.look.bad = bad;
            cx.notify();
        }
    }

    /// Shows the text without letting it be changed.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.look.disabled = disabled;
        cx.notify();
    }

    /// Turns "Add variable" off, such as when the text has the one it can have.
    pub fn set_takes_variable(&mut self, takes: bool, cx: &mut Context<Self>) {
        self.variable = Some(takes);
        cx.notify();
    }

    /// Has a cross at its right that takes the field away.
    pub fn set_cross(&mut self, cross: bool, cx: &mut Context<Self>) {
        if self.cross != cross {
            self.cross = cross;
            cx.notify();
        }
    }

    /// Shows a variable as a small tag in front of the text, such as the end of an address
    /// that differs for everybody.
    pub fn set_before(&mut self, tag: Option<SharedString>, cx: &mut Context<Self>) {
        self.before = tag;
        cx.notify();
    }

    /// The cross that takes the field away.
    fn draw_cross(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        div()
            .id("remove-field")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.0))
            .ml(px(6.0))
            .mr(px(-6.0))
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.fill))
            .on_click(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(FormFieldEvent::Removed);
            }))
            .child(svg().data(icons::X).size(px(12.0)).text_color(colors.soft))
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        cx.emit(FormFieldEvent::Changed);
        cx.notify();
        self.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            this.update(cx, |_, cx| cx.emit(FormFieldEvent::Paused))
                .ok();
        }));
    }
}

impl EventEmitter<FormFieldEvent> for FormText {}

impl Focusable for FormText {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for FormText {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let held = self.input.focus_handle(cx).is_focused(window);
        let text = self.text(cx).to_string();
        let counted = self.max.filter(|_| held || !self.quiet_count);
        let count = counted.map(|max| {
            form_count(&text, max, cx)
                .pl(px(8.0))
                .when(self.in_dialog, |this| {
                    this.text_size(px(12.0)).text_color(colors.soft)
                })
        });
        let cross = self.cross.then(|| self.draw_cross(cx));
        let tag = self.before.clone().map(|tag| {
            div()
                .flex_none()
                .mr(px(6.0))
                .px(px(6.0))
                .rounded(px(CORNER_SMALL))
                .border_1()
                .border_color(colors.wait_line)
                .bg(colors.wait_fill)
                .text_button()
                .text_color(colors.wait)
                .child(tag)
        });
        let start = self.start.clone().map(|start| {
            let start = div().flex_none().child(start);
            start.mr(px(self.start_room)).text_color(colors.soft)
        });
        let variable = self.variable.map(|takes| {
            let ink = if takes { colors.ink } else { colors.off };
            div()
                .id("add-variable")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .h(px(22.0))
                .ml(px(10.0))
                .pl(px(10.0))
                .border_l_1()
                .border_color(colors.line)
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .when(takes, |this| {
                    this.cursor_pointer().on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(FormFieldEvent::VariableWanted);
                    }))
                })
                .child(svg().data(icons::PLUS).size(px(13.0)).text_color(ink))
                .child("Add variable")
        });
        let frame = form_frame(self.look, held, cx)
            .id("form-text")
            .h(px(self.height))
            .px(px(9.0))
            .children(tag)
            .children(start);
        let frame = if self.look.disabled {
            frame.child(div().flex_1().min_w_0().truncate().child(text))
        } else {
            let input = self.input.clone();
            frame
                .on_click(cx.listener(|this, _, window, cx| {
                    let focus = this.input.focus_handle(cx);
                    window.focus(&focus, cx);
                }))
                .child(div().flex_1().min_w_0().child(input))
        };
        frame.children(count).children(cross).children(variable)
    }
}
