//! A text field of several lines for a form, with the bar under it that the words of a
//! message need.

use blank_theme::ActiveTheme;
use blank_ui::{LongTextInput, LongTextInputEvent, TextStyles, icons, sizes::CORNER_SMALL};
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Render, Stateful,
    Subscription, Task, Window, div, prelude::*, px, svg,
};

use super::{
    emoji::EmojiMenu,
    form_frame::{FieldLook, FormFieldEvent, TYPING_PAUSE, form_count, form_frame},
};
use crate::actions::Dismiss;

/// The signs WhatsApp puts around words, with what they do and their icons.
const SIGNS: [(&str, &str, &[u8]); 4] = [
    ("*", "Bold", icons::BOLD),
    ("_", "Italic", icons::ITALIC),
    ("~", "Strikethrough", icons::STRIKETHROUGH),
    ("```", "Monospace", icons::CODE),
];
/// The room around the text, and above and below it in a dialog.
const PAD: f32 = 10.0;
const DIALOG_PAD: f32 = 8.0;
const LINE: f32 = 18.0;

/// What stands in the bar under the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bar {
    None,
    /// The counter and "Add variable".
    Variable,
    /// The counter, emoji, the signs and "Add variable".
    Signs,
}

/// A text field of several lines, as wide as its cell.
pub struct FormArea {
    input: Entity<LongTextInput>,
    emoji: Entity<EmojiMenu>,
    height: f32,
    pad: f32,
    max: usize,
    look: FieldLook,
    bar: Bar,
    /// What the button that puts something in says.
    adds: &'static str,
    pause: Option<Task<()>>,
    _heard: [Subscription; 3],
}

impl FormArea {
    /// A field `height` high, without the bar, that holds at most `max` characters.
    pub fn new(height: f32, max: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::make(height, false, max, window, cx)
    }

    /// The same for a dialog, with less room above and below the text. Escape closes the
    /// dialog from here too.
    pub fn in_dialog(height: f32, max: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::make(height, true, max, window, cx)
    }

    fn make(
        height: f32,
        in_dialog: bool,
        max: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pad = if in_dialog { DIALOG_PAD } else { PAD };
        let inside = height - 2.0 * pad;
        let input = cx.new(|cx| {
            LongTextInput::new(window, cx)
                .unboxed(px(inside))
                .with_line_height(LINE)
                .with_max_lines((inside / LINE) as usize)
                .with_max_length(max)
                .escape_leaves_text()
        });
        let emoji = cx.new(|cx| EmojiMenu::new(26.0, cx));
        let typed = cx.subscribe_in(
            &input,
            window,
            move |this, _, event, window, cx| match event {
                LongTextInputEvent::Changed => this.typed(cx),
                LongTextInputEvent::Cancelled if in_dialog => {
                    window.dispatch_action(Box::new(Dismiss), cx);
                }
                LongTextInputEvent::Cancelled | LongTextInputEvent::Submitted(_) => {}
            },
        );
        let left = cx.on_blur(&input.focus_handle(cx), window, |this, _, cx| {
            this.pause = None;
            cx.emit(FormFieldEvent::Left);
            cx.notify();
        });
        let picked = cx.subscribe_in(&emoji, window, |this, _, emoji, window, cx| {
            this.insert(emoji.0, window, cx);
        });
        Self {
            input,
            emoji,
            height,
            pad,
            max,
            look: FieldLook::default(),
            bar: Bar::None,
            adds: "Add variable",
            pause: None,
            _heard: [typed, left, picked],
        }
    }

    /// Has a bar with the counter and "Add variable".
    pub fn with_variable(mut self) -> Self {
        self.bar = Bar::Variable;
        self
    }

    /// Has the same bar for a message with a promo code: its button says "Add code".
    pub fn with_code(mut self) -> Self {
        self.adds = "Add code";
        self.with_variable()
    }

    /// Has the whole bar: counter, emoji, bold, italic, crossed out, code, "Add variable".
    pub fn with_signs(mut self) -> Self {
        self.bar = Bar::Signs;
        self
    }

    pub fn text<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).text()
    }

    /// Puts `text` in. Tells the owner only when it is another text.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text(text, cx));
    }

    /// Lets the field hold another number of characters.
    pub fn set_max(&mut self, max: usize, cx: &mut Context<Self>) {
        self.max = max;
        self.input.update(cx, |input, _| input.set_max_length(max));
        cx.notify();
    }

    /// Types `text` where the caret is, in place of what is selected, and holds the field.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.insert(text, window, cx));
        self.hold(window, cx);
    }

    /// Marks the field red.
    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        if self.look.bad != bad {
            self.look.bad = bad;
            cx.notify();
        }
    }

    fn hold(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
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

    /// One button of the bar.
    fn sign(&self, name: &'static str, icon: &'static [u8], cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        div()
            .id(name)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.fill))
            .child(svg().data(icon).size(px(14.0)).text_color(colors.soft))
    }

    fn bar(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let emoji = self.emoji.clone();
        let emoji = self
            .sign("Emoji", icons::SMILE, cx)
            .on_click(move |click, window, cx| {
                emoji.update(cx, |emoji, cx| emoji.toggle(click, window, cx));
            });
        let emoji = div().relative().child(emoji).child(self.emoji.clone());
        let signs = SIGNS.map(|(sign, name, icon)| {
            self.sign(name, icon, cx)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.input
                        .update(cx, |input, cx| input.surround(sign, sign, window, cx));
                    this.hold(window, cx);
                }))
        });
        let variable = div()
            .id("add-variable")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .h(px(26.0))
            .ml(px(4.0))
            .px(px(8.0))
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .text_button()
            .hover(move |style| style.bg(colors.fill))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FormFieldEvent::VariableWanted)))
            .child(
                svg()
                    .data(icons::PLUS)
                    .size(px(14.0))
                    .text_color(colors.ink),
            )
            .child(self.adds);
        let count = form_count(self.text(cx), self.max, cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .h(px(34.0))
            .pl(px(10.0))
            .pr(px(5.0))
            .border_t_1()
            .border_color(colors.line)
            .child(count)
            .child(div().flex_1())
            .when(self.bar == Bar::Signs, |this| {
                this.child(emoji).children(signs)
            })
            .child(variable)
    }
}

impl EventEmitter<FormFieldEvent> for FormArea {}

impl Focusable for FormArea {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for FormArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let held = self.input.focus_handle(cx).is_focused(window);
        let bar = (self.bar != Bar::None).then(|| self.bar(cx));
        let text = div()
            .w_full()
            .h(px(self.height))
            .px(px(PAD))
            .py(px(self.pad))
            .child(self.input.clone());
        form_frame(self.look, held, cx)
            .flex_col()
            .items_stretch()
            .child(text)
            .children(bar)
    }
}
