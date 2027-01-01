//! A field of a form that holds a file.

use blank_theme::ActiveTheme;
use gpui::{
    App, ClickEvent, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Window, div,
    prelude::*, px,
};

use super::form_frame::{FieldLook, form_frame};

/// Takes the click on "Choose file".
type Choose = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Says which file is chosen, with "Choose file" at its right. The owner asks for the file.
#[derive(IntoElement)]
pub struct FileField {
    id: ElementId,
    name: Option<SharedString>,
    empty: SharedString,
    bad: bool,
    height: f32,
    choose: Choose,
}

impl FileField {
    /// A field without a file. `choose` is called to ask for one.
    pub fn new(
        id: impl Into<ElementId>,
        choose: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: None,
            empty: "No file chosen".into(),
            bad: false,
            height: 30.0,
            choose: Box::new(choose),
        }
    }

    /// The name of the file it holds.
    pub fn name(mut self, name: Option<impl Into<SharedString>>) -> Self {
        self.name = name.map(Into::into);
        self
    }

    /// What it says while it holds no file.
    pub fn empty(mut self, words: impl Into<SharedString>) -> Self {
        self.empty = words.into();
        self
    }

    /// Is as high as the other fields of its page.
    pub fn high(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Marks the field red.
    pub fn bad(mut self, bad: bool) -> Self {
        self.bad = bad;
        self
    }
}

impl RenderOnce for FileField {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = FieldLook {
            bad: self.bad,
            disabled: false,
        };
        let name = self.name.unwrap_or(self.empty);
        let wait = cx.theme().colors.wait;
        form_frame(look, false, cx)
            .h(px(self.height))
            .px(px(9.0))
            .gap(px(10.0))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                div()
                    .id(self.id)
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(wait)
                    .cursor_pointer()
                    .on_click(self.choose)
                    .child("Choose file"),
            )
    }
}
