//! The field that gives a number its name.

use blank_theme::ActiveTheme;
use blank_ui::{TextInput, TextInputEvent, TextStyles};
use blank_whatsapp::SaveNumber;
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, Render, SharedString, Subscription,
    Window, div, prelude::*, px,
};

use super::doing::run;
use crate::whatsapp::{
    Frame,
    parts::{FieldLook, form_frame},
};

/// The number has this name now.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Named(pub(super) String);

/// The name of one number, to be changed.
pub(super) struct NumberName {
    frame: Frame,
    /// The name it has now, which is how the number is known.
    number: String,
    input: Entity<TextInput>,
    saving: bool,
    /// Why the name could not be saved.
    failure: Option<SharedString>,
    _typed: Subscription,
}

impl EventEmitter<Named> for NumberName {}

impl NumberName {
    pub(super) fn new(
        number: String,
        frame: Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(window, cx));
        input.update(cx, |input, cx| input.set_text(number.clone(), cx));
        let typed = cx.subscribe(&input, |this, _, event, cx| match event {
            TextInputEvent::Changed => {
                this.failure = None;
                cx.notify();
            }
            TextInputEvent::Submitted(_) => this.save(cx),
        });
        Self {
            frame,
            number,
            input,
            saving: false,
            failure: None,
            _typed: typed,
        }
    }

    /// Whether the new name is on its way.
    pub(super) fn is_saving(&self) -> bool {
        self.saving
    }

    /// Gives the number the name in the field, and says so with [`Named`].
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.input.read(cx).text().trim().to_string();
        if self.saving {
            return;
        }
        if name.is_empty() {
            self.failure = Some("Enter the name.".into());
        } else if name == self.number {
            cx.emit(Named(name));
        } else {
            self.saving = true;
            let with = SaveNumber {
                number: self.number.clone(),
                new_name: Some(name.clone()),
                ..SaveNumber::default()
            };
            run::<SaveNumber, _>(&self.frame, &with, cx, |this, refused, cx| {
                this.saving = false;
                match refused.into_iter().next() {
                    Some(refusal) => this.failure = Some(refusal.why.into()),
                    None => cx.emit(Named(name)),
                }
                cx.notify();
            });
        }
        cx.notify();
    }
}

impl Focusable for NumberName {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for NumberName {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.input.focus_handle(cx);
        let look = FieldLook {
            bad: self.failure.is_some(),
            ..FieldLook::default()
        };
        let field = form_frame(look, focus.is_focused(window), cx)
            .id("number-name")
            .h(px(28.0))
            .px(px(10.0))
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .child(div().flex_1().min_w_0().child(self.input.clone()));
        let failure = self.failure.clone().map(|why| {
            div()
                .mt(px(5.0))
                .text_meta()
                .text_color(cx.theme().colors.bad)
                .child(why)
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(field)
            .children(failure)
    }
}
