//! The windows whose fields grow: reply buttons, and a list with its sections and options.

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, TextStyles, icons,
    sizes::{CONTROL_HEIGHT, CORNER_CONTAINER, CORNER_CONTROL},
};
use blank_whatsapp::{
    Content,
    rules::message::{
        LONGEST_BODY, LONGEST_BUTTON, LONGEST_HEADER, LONGEST_NOTE, LONGEST_OPTION, LONGEST_TEXT,
        MOST_BUTTONS, MOST_OPTIONS,
    },
};
use gpui::{AnyElement, App, Context, Div, Stateful, Window, div, prelude::*, px, svg};

use super::{
    fields::{LineLook, Shape, counted, halves},
    say::SayDialog,
};
use crate::whatsapp::parts::FormCell;

impl SayDialog {
    /// Adds one more of something, and holds its first field.
    pub(super) fn add(&mut self, at: &str, cx: &mut Context<Self>) {
        self.hold = self.written.add(at);
        self.changed(cx);
    }

    /// Takes something away, and keeps what was wrong with the others.
    pub(super) fn remove(&mut self, at: &str, cx: &mut Context<Self>) {
        self.written.remove(at);
        let all = at.split('.').next().unwrap_or(at);
        self.mistakes.forget(all);
        self.fill_again(cx);
        for (name, field) in &self.fields {
            if name.starts_with(all) && !field.shape.text(cx).is_empty() {
                self.mistakes.reached(name);
            }
        }
        self.changed(cx);
    }

    /// The quiet button that adds one more. It starts where the fields above it start.
    fn more(&self, at: String, words: &'static str, full: bool, cx: &mut Context<Self>) -> Div {
        let button = self.more_button(&at, words, full, cx).when(!full, |this| {
            this.on_click(cx.listener(move |this, _, _, cx| this.add(&at, cx)))
        });
        div().flex().ml(px(-8.0)).child(button)
    }

    /// That button as it looks.
    pub(super) fn more_button(
        &self,
        at: &str,
        words: &'static str,
        full: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let ink = if full { colors.off } else { colors.soft };
        div()
            .id(format!("add-{at}"))
            .flex()
            .items_center()
            .gap(px(7.0))
            .h(px(CONTROL_HEIGHT))
            .px(px(13.0))
            .rounded(px(CORNER_CONTROL))
            .text_button()
            .text_color(ink)
            .child(svg().data(icons::PLUS).size(px(14.0)).text_color(ink))
            .child(words)
            .when(!full, |this| {
                this.cursor_pointer()
                    .hover(move |style| style.bg(colors.fill))
            })
    }

    /// The cross beside something that can be taken away.
    fn cross(&self, at: String, off: bool, cx: &mut Context<Self>) -> Button {
        Button::new(format!("remove-{at}"), "")
            .quiet()
            .icon_only(icons::X)
            .disabled(off)
            .on_click(cx.listener(move |this, _, _, cx| this.remove(&at, cx)))
    }

    /// The fields of a message with answers to tap.
    pub(super) fn reply_buttons(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let count = match &self.written.content {
            Content::Buttons { buttons, .. } => buttons.len(),
            _ => 0,
        };
        let mut rows = div().flex().flex_col().gap(px(6.0));
        for place in 0..count {
            let at = format!("buttons.{place}");
            let line = self.line(&at, counted(LONGEST_BUTTON), window, cx);
            if let Some(Shape::Line(line)) = self.fields.get(&at).map(|field| &field.shape) {
                line.update(cx, |line, cx| line.set_cross(count > 1, cx));
            }
            let mistakes = self.mistakes.at(&at);
            rows = rows.child(FormCell::new("").mistakes(mistakes).child(line));
        }
        if count < MOST_BUTTONS {
            let more = self.more("buttons".to_string(), "Add button", false, cx);
            rows = rows.child(more);
        }
        vec![
            self.header(window, cx).into_any_element(),
            self.message(LONGEST_BODY, window, cx).into_any_element(),
            FormCell::new("Buttons")
                .close()
                .child(rows)
                .into_any_element(),
            self.footer(window, cx).into_any_element(),
        ]
    }

    /// The fields of a list behind one button.
    pub(super) fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sections: Vec<usize> = match &self.written.content {
            Content::List { sections, .. } => {
                let sections = sections.iter();
                sections.map(|section| section.options.len()).collect()
            }
            _ => Vec::new(),
        };
        let options = self.written.options();
        let header = counted(LONGEST_HEADER);
        let header = self.cell("Header", "header", header, window, cx).optional();
        let button = self.button_text("button", window, cx);
        let mut all = vec![
            self.message(LONGEST_TEXT, window, cx).into_any_element(),
            halves(button, Some(header)).into_any_element(),
        ];
        for (place, rows) in sections.iter().enumerate() {
            let only = sections.len() < 2;
            all.push(
                self.section(place, *rows, only, options, window, cx)
                    .into_any_element(),
            );
        }
        let full = options >= MOST_OPTIONS;
        let more = Button::new("add-sections", "Add section")
            .plain()
            .icon(icons::PLUS)
            .disabled(full)
            .on_click(cx.listener(|this, _, _, cx| this.add("sections", cx)));
        let end = div()
            .flex()
            .items_center()
            .justify_between()
            .text_color(cx.theme().colors.soft)
            .child(more)
            .child(format!("{options} of {MOST_OPTIONS} options"));
        all.push(end.into_any_element());
        all.push(self.footer(window, cx).into_any_element());
        all
    }

    /// One section of a list in its box, with a row for each option.
    fn section(
        &mut self,
        place: usize,
        rows: usize,
        only: bool,
        options: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let section = format!("sections.{place}");
        let mut lines = div().flex().flex_col().gap(px(6.0));
        for row in 0..rows {
            lines =
                lines.child(self.option(format!("{section}.options.{row}"), options, window, cx));
        }
        let more = format!("{section}.options");
        let more = self.more(more, "Add option", options >= MOST_OPTIONS, cx);
        self.section_box(place, only, lines.child(more), window, cx)
    }

    /// The box of a section: its title, and `lines` below it. The `only` one can't be taken
    /// away.
    pub(super) fn section_box(
        &mut self,
        place: usize,
        only: bool,
        lines: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let section = format!("sections.{place}");
        let title = format!("{section}.title");
        let title = self.cell("Section", &title, counted(LONGEST_OPTION), window, cx);
        let cross = (!only).then(|| self.cross(section.clone(), false, cx));
        let top = div()
            .flex()
            .items_end()
            .gap(px(6.0))
            .mb(px(12.0))
            .child(div().flex_1().min_w_0().child(title))
            .children(cross.map(|cross| div().pb(px(1.0)).child(cross)));
        let colors = cx.theme().colors;
        div()
            .pt(px(12.0))
            .px(px(12.0))
            .pb(px(8.0))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.bg)
            .child(top)
            .child(lines)
    }

    /// One option: its name, its note and the cross that takes it away.
    fn option(
        &mut self,
        at: String,
        options: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let look = |max, placeholder| LineLook {
            max: Some(max),
            placeholder,
            quiet: true,
        };
        let (name, note) = (format!("{at}.name"), format!("{at}.note"));
        let first = self.line(&name, look(LONGEST_OPTION, "Option"), window, cx);
        let second = look(LONGEST_NOTE, "Description, optional");
        let second = self.line(&note, second, window, cx);
        let cross = self.cross(at, options < 2, cx);
        let row = div()
            .flex()
            .items_start()
            .gap(px(6.0))
            .child(
                div()
                    .flex_grow(1.0)
                    .flex_basis(px(0.0))
                    .min_w_0()
                    .child(first),
            )
            .child(
                div()
                    .flex_grow(1.3)
                    .flex_basis(px(0.0))
                    .min_w_0()
                    .child(second),
            )
            .child(cross);
        let mistakes = [self.mistakes.at(&name), self.mistakes.at(&note)].concat();
        FormCell::new("").mistakes(mistakes).child(row)
    }
}
