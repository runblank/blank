//! The field of one variable: a column of the list, which differs for each person, or a text
//! that is the same for everybody.

use blank_theme::ActiveTheme;
use blank_ui::{TextInput, TextInputEvent, icons, sizes::CORNER_SMALL};
use gpui::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Render, SharedString, Stateful, Subscription, Window, div, prelude::*, px, svg,
};

use blank_whatsapp::ValueFrom;

use crate::whatsapp::parts::{FieldLook, Menu, MenuChoice, MenuEvent, MenuLine, form_frame};

/// How high a field is.
pub const FIELD: f32 = 30.0;

/// The key in the menu that stands for a text. No column has it.
const A_TEXT: &str = "";

/// The value comes from somewhere else now.
pub struct ValueChanged(pub ValueFrom);

pub struct ValueField {
    input: Entity<TextInput>,
    /// What stands in the field when somebody chooses a text.
    sample: String,
    /// The columns to choose from, each with what stands above it.
    columns: Vec<(SharedString, SharedString)>,
    /// The column it comes from, when it comes from one.
    column: Option<SharedString>,
    bad: bool,
    menu: Entity<Menu>,
    _heard: [Subscription; 2],
}

impl EventEmitter<ValueChanged> for ValueField {}

impl ValueField {
    /// A field that takes at most so many characters. `sample` is the text it offers.
    pub fn new(
        most: Option<usize>,
        sample: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let input = TextInput::new(window, cx).with_tab_stop();
            match most {
                Some(most) => input.with_max_length(most),
                None => input,
            }
        });
        let menu = cx.new(|cx| Menu::new(FIELD, window, cx));
        let typed = cx.subscribe(&input, |this, input, event, cx| {
            if *event == TextInputEvent::Changed && this.column.is_none() {
                let text = input.read(cx).text().to_string();
                cx.emit(ValueChanged(ValueFrom::Text(text)));
            }
        });
        let taken = cx.subscribe_in(&menu, window, |this, _, event, window, cx| {
            let MenuEvent::Taken(key) = event;
            if key != A_TEXT {
                cx.emit(ValueChanged(ValueFrom::Column(key.to_string())));
                return;
            }
            cx.emit(ValueChanged(ValueFrom::Text(this.sample.clone())));
            window.focus(&this.input.focus_handle(cx), cx);
        });
        Self {
            input,
            sample,
            columns: Vec::new(),
            column: None,
            bad: false,
            menu,
            _heard: [typed, taken],
        }
    }

    /// Shows where the value comes from, and which columns it could come from.
    pub fn show(
        &mut self,
        from: &ValueFrom,
        columns: Vec<(SharedString, SharedString)>,
        bad: bool,
        cx: &mut Context<Self>,
    ) {
        let column = match from {
            ValueFrom::Column(column) => Some(SharedString::from(column.clone())),
            ValueFrom::Text(_) => None,
        };
        if (&self.columns, &self.column, self.bad) != (&columns, &column, bad) {
            (self.columns, self.column, self.bad) = (columns, column, bad);
            cx.notify();
        }
        if let ValueFrom::Text(text) = from
            && self.input.read(cx).text() != text
        {
            self.input.update(cx, |input, cx| input.set_text(text, cx));
        }
    }

    pub fn menu(&self) -> &Entity<Menu> {
        &self.menu
    }

    fn open(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let columns = self.columns.iter().map(|(name, title)| {
            let chosen = self.column.as_ref() == Some(name);
            MenuChoice::new(name.clone(), title.clone())
                .chosen(chosen)
                .into()
        });
        let mut lines: Vec<MenuLine> = columns.collect();
        if !lines.is_empty() {
            lines.push(MenuLine::Separator);
        }
        lines.push(MenuChoice::new(A_TEXT, "Type a text").into());
        self.menu
            .update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    /// The button at the right that opens the choices.
    fn button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        div()
            .id("value-from")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(24.0))
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.fill))
            .on_click(cx.listener(|this, click: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open(click, window, cx);
            }))
            .child(
                svg()
                    .data(icons::CHEVRON_DOWN)
                    .size(px(13.0))
                    .text_color(colors.soft),
            )
    }
}

impl Focusable for ValueField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for ValueField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let held = self.column.is_none() && self.input.focus_handle(cx).is_focused(window);
        let look = FieldLook {
            bad: self.bad,
            disabled: false,
        };
        let frame = form_frame(look, held, cx)
            .id("value-field")
            .h(px(FIELD))
            .pl(px(9.0))
            .pr(px(3.0));
        let title = self.column.as_ref().map(|column| {
            let mut columns = self.columns.iter();
            let known = columns.find(|(name, _)| name == column);
            known.map_or_else(|| column.clone(), |(_, title)| title.clone())
        });
        let frame = match title {
            Some(title) => frame.child(
                div().flex().flex_1().min_w_0().child(
                    div()
                        .h(px(20.0))
                        .ml(px(-4.0))
                        .px(px(7.0))
                        .rounded(px(CORNER_SMALL))
                        .border_1()
                        .border_color(colors.wait_line)
                        .bg(colors.wait_fill)
                        .line_height(px(18.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.wait)
                        .truncate()
                        .child(title),
                ),
            ),
            None => frame
                .on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.input.focus_handle(cx), cx);
                }))
                .child(div().flex_1().min_w_0().child(self.input.clone())),
        };
        div()
            .relative()
            .w_full()
            .child(frame.child(self.button(cx)))
            .child(self.menu.clone())
    }
}
