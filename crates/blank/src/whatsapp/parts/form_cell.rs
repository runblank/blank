//! The places of a form: sections with a line between them, four columns in each, and in every
//! cell a label, a field and what is wrong with it.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::{Fix, Refusal};
use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, RenderOnce, SharedString, Stateful, Window, div,
    prelude::*, px,
};

/// The room at both sides of a form.
pub const FORM_SIDE: f32 = 26.0;

/// The width a form keeps for as long as the phone beside it can give way.
const FORM_WIDTH: f32 = 440.0;

/// The box that holds the sections of a form and scrolls them.
pub fn form_page() -> Stateful<Div> {
    div()
        .id("form")
        .flex()
        .flex_col()
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .flex_basis(px(FORM_WIDTH))
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(FORM_SIDE))
}

/// One section of a form: four columns of the same width, for [`FormCell`]s. Every section but
/// the first one has a line above it.
pub fn form_section(first: bool, cx: &App) -> Div {
    div()
        .flex_none()
        .grid()
        .grid_cols(4)
        .gap_x(px(16.0))
        .gap_y(px(18.0))
        .pt(px(22.0))
        .pb(px(26.0))
        .when(!first, |this| {
            this.border_t_1().border_color(cx.theme().colors.line)
        })
}

/// Does what a mistake offers to put right.
type TakeFix = Rc<dyn Fn(Fix, &mut Window, &mut App)>;

/// A cell of a form: a label, the field as its child, and under it what is wrong.
#[derive(IntoElement)]
pub struct FormCell {
    label: SharedString,
    optional: bool,
    beside: bool,
    small: bool,
    soft: bool,
    close: bool,
    columns: u16,
    mistakes: Vec<Refusal>,
    grave: bool,
    fix: Option<TakeFix>,
    field: Vec<AnyElement>,
}

impl FormCell {
    /// A cell two columns wide. Without words it has no label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            optional: false,
            beside: false,
            small: false,
            soft: false,
            close: false,
            columns: 2,
            mistakes: Vec::new(),
            grave: false,
            fix: None,
            field: Vec::new(),
        }
    }

    /// Says "Optional" beside the label.
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    /// Says "Optional" a little closer to the label, in the form of a template.
    pub fn optional_beside(mut self) -> Self {
        self.beside = true;
        self.optional()
    }

    /// Makes the label a small quiet one, for the fields that belong to one thing.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Writes the label quietly in the size of the text, for the values in a dialog.
    pub fn quiet(mut self) -> Self {
        self.soft = true;
        self
    }

    /// Puts the label a little closer to the field, for the fields of a dialog.
    pub fn close(mut self) -> Self {
        self.close = true;
        self
    }

    /// Makes it this many of the four columns wide.
    pub fn columns(mut self, columns: u16) -> Self {
        self.columns = columns;
        self
    }

    /// Says these mistakes under the field.
    pub fn mistakes<'a>(mut self, mistakes: impl IntoIterator<Item = &'a Refusal>) -> Self {
        self.mistakes = mistakes.into_iter().cloned().collect();
        self
    }

    /// Writes what only warns in the colour of a notice instead of grey, because it is likely
    /// to go wrong later.
    pub fn grave_warnings(mut self) -> Self {
        self.grave = true;
        self
    }

    /// Takes the click on what a mistake offers to put right.
    pub fn on_fix(mut self, fix: impl Fn(Fix, &mut Window, &mut App) + 'static) -> Self {
        self.fix = Some(Rc::new(fix));
        self
    }

    fn label(&self, cx: &App) -> Div {
        let colors = cx.theme().colors;
        // A space stands before "Optional" too, unless it is right beside the label.
        let gap = match (self.small, self.close) {
            _ if self.beside => 6.0,
            (true, _) => 8.5,
            (false, true) => 7.5,
            (false, false) => 9.5,
        };
        let line = div().flex().gap(px(gap));
        let line = match (self.small, self.soft) {
            (true, _) => line.mb(px(4.0)).text_meta().text_color(colors.soft),
            (false, true) => line.mb(px(4.0)).text_body().text_color(colors.soft),
            (false, false) => {
                let room = if self.close { 5.0 } else { 6.0 };
                line.mb(px(room)).text_button().text_color(colors.ink)
            }
        };
        let words = div().min_w_0().child(self.label.clone());
        line.child(words).when(self.optional, |this| {
            let optional = div().font_weight(FontWeight::NORMAL);
            this.child(optional.text_color(colors.soft).child("Optional"))
        })
    }

    /// What is wrong, and right behind the words what Blank can do about it.
    fn mistake(&self, at: usize, mistake: &Refusal, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let ink = match (mistake.warns, self.grave) {
            (false, _) => colors.bad,
            (true, true) => colors.note_ink,
            (true, false) => colors.soft,
        };
        let line = div()
            .mt(px(if at == 0 { 5.0 } else { 3.0 }))
            .text_meta()
            .text_color(ink);
        let Some((fix, take)) = mistake.fix.zip(self.fix.clone()) else {
            return line.child(mistake.why.clone());
        };
        let place = mistake.at.as_deref().unwrap_or_default();
        line.flex()
            .flex_wrap()
            .gap_x(px(7.0))
            .child(div().min_w_0().child(mistake.why.clone()))
            .child(
                div()
                    .id(SharedString::from(format!("fix-{place}-{at}")))
                    .cursor_pointer()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.wait)
                    .hover(|link| link.underline())
                    .on_click(move |_, window, cx| take(fix, window, cx))
                    .child(fix_words(fix)),
            )
    }
}

/// What the button beside a mistake says.
fn fix_words(fix: Fix) -> &'static str {
    match fix {
        Fix::Renumber => "Renumber",
        Fix::AddHttps => "Add https://",
        Fix::RemoveEmptyLines => "Remove the rest",
    }
}

impl ParentElement for FormCell {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.field.extend(elements);
    }
}

impl RenderOnce for FormCell {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let label = (!self.label.is_empty()).then(|| self.label(cx));
        let field = std::mem::take(&mut self.field);
        let mistakes = self.mistakes.iter().enumerate();
        let mistakes: Vec<Div> = mistakes
            .map(|(at, mistake)| self.mistake(at, mistake, cx))
            .collect();
        div()
            .col_span(self.columns)
            .flex()
            .flex_col()
            .min_w_0()
            .children(label)
            .children(field)
            .children(mistakes)
    }
}
