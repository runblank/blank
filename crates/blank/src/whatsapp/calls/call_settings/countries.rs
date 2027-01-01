//! The field for the countries whose people see the button to call: all countries to tick.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTROL};
use blank_whatsapp::countries;
use gpui::{
    BoxShadow, ClickEvent, Context, Div, Entity, EventEmitter, Focusable, MouseDownEvent, Pixels,
    Point, Render, Subscription, Window, div, prelude::*, px, svg,
};

use super::FIELD;
use crate::{
    actions::Dismiss,
    whatsapp::parts::{
        FindEvent, FindField, popup_frame, popup_line, popup_under, pressed_at, tick_mark,
    },
};

/// How high the countries grow before they scroll.
const MOST: f32 = 300.0;

/// Somebody ticked the country with this code, or took its tick away.
pub(super) struct CountryTurned(pub String);

/// The field and, while it is open, the countries under it.
pub(super) struct CountryMenu {
    /// What the field says.
    words: String,
    ticked: Vec<String>,
    find: Option<(Entity<FindField>, Subscription)>,
    open: bool,
    /// Where the press was that closed it, so that the same press doesn't open it again.
    closed_by: Option<Point<Pixels>>,
}

impl EventEmitter<CountryTurned> for CountryMenu {}

impl CountryMenu {
    pub fn new() -> Self {
        Self {
            words: String::new(),
            ticked: Vec::new(),
            find: None,
            open: false,
            closed_by: None,
        }
    }

    /// Shows which countries are ticked now.
    pub fn show(&mut self, words: String, ticked: &[String], cx: &mut Context<Self>) {
        if self.words != words || self.ticked != ticked {
            self.words = words;
            self.ticked = ticked.to_vec();
            cx.notify();
        }
    }

    /// Closes the countries. Returns whether they were open.
    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        std::mem::take(&mut self.open)
    }

    fn toggle(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = self.closed_by.take();
        if self.open || press.is_some_and(|press| pressed_at(click) == Some(press)) {
            self.close(cx);
            return;
        }
        self.open = true;
        let find = cx.new(|cx| FindField::new("Search countries", window, cx));
        let heard = cx.subscribe(&find, |_, _, _: &FindEvent, cx| cx.notify());
        window.focus(&find.focus_handle(cx), cx);
        self.find = Some((find, heard));
        cx.notify();
    }

    fn pressed_outside(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed_by = Some(event.position);
        self.close(cx);
    }

    /// The countries that hold what is searched, with a tick box each.
    fn lines(&self, cx: &mut Context<Self>) -> Div {
        let find = self.find.as_ref().map(|(find, _)| find.clone());
        let words = find.as_ref().map(|find| find.read(cx).words(cx));
        let words = words.unwrap_or_default().to_lowercase();
        let mut shown: Vec<_> = countries()
            .filter(|(_, name)| name.to_lowercase().contains(&words))
            .collect();
        shown.sort_by_key(|(_, name)| *name);
        let lines = shown.into_iter().map(|(code, name)| {
            let ticked = self.ticked.iter().any(|known| known == code);
            popup_line(code, false, cx)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(CountryTurned(code.to_string()));
                }))
                .child(tick_mark(ticked, cx))
                .child(name)
        });
        let lines: Vec<_> = lines.collect();
        popup_frame(cx)
            .flex()
            .flex_col()
            .w_full()
            .p(px(4.0))
            .children(find.map(|find| div().pb(px(4.0)).child(find)))
            .child(
                div()
                    .id("countries")
                    .flex()
                    .flex_col()
                    .max_h(px(MOST))
                    .overflow_y_scroll()
                    .children(lines),
            )
    }
}

impl Render for CountryMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let field = div()
            .id("countries-field")
            .flex()
            .items_center()
            .gap(px(5.0))
            .h(px(FIELD))
            .px(px(9.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(if self.open { colors.focus } else { colors.edge })
            .bg(colors.field)
            .cursor_pointer()
            .when(self.open, |this| {
                this.shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
            })
            .on_click(cx.listener(Self::toggle))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.words.clone()),
            )
            .child(
                svg()
                    .data(icons::CHEVRON_DOWN)
                    .flex_none()
                    .size(px(13.0))
                    .text_color(colors.soft),
            );
        let menu = self.open.then(|| {
            let menu = div()
                .id("country-menu")
                .w(px(300.0))
                .on_action(cx.listener(|this, _: &Dismiss, _, cx| {
                    this.close(cx);
                }))
                .on_mouse_down_out(cx.listener(Self::pressed_outside))
                .child(self.lines(cx));
            popup_under(FIELD, menu)
        });
        div().relative().w_full().child(field).children(menu)
    }
}
