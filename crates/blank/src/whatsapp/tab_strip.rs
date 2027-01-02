//! The room of the tabs in the title row. In a row too narrow for all of them WhatsApp's name
//! goes first, and then the tabs scroll sideways.

use std::{cell::Cell, rc::Rc};

use blank_theme::ActiveTheme;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Pixels, ScrollHandle, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};

use super::WhatsAppView;

/// The room before WhatsApp's name.
const BEFORE_NAME: f32 = 9.0;

/// What stands in the row beside the tabs and the name: the logo, the room around it, and the
/// widest buttons of a tab. It is the same for every tab, so that none of them moves when
/// another one opens.
const BESIDE: f32 = 300.0;

/// How wide the edge is at which cut off tabs fade out.
const FADE: f32 = 28.0;

/// What the tabs were last brought into sight for: the one that shows, and the room there was.
type Stood = (usize, Pixels);

/// The strip with the tabs.
#[derive(Clone, Default)]
pub(super) struct TabStrip {
    scroll: ScrollHandle,
    /// WhatsApp's name has gone.
    nameless: Rc<Cell<bool>>,
    /// How wide the name is, with the room before it.
    name: Rc<Cell<Pixels>>,
    stood: Rc<Cell<Option<Stood>>>,
}

impl TabStrip {
    /// WhatsApp's name, where there is room for it.
    pub(super) fn name(&self) -> Option<Div> {
        let wide = self.name.clone();
        let measure = canvas(
            move |bounds, _, _| wide.set(bounds.size.width + px(BEFORE_NAME)),
            |_, _, _, _| {},
        );
        let name = div().relative().ml(px(BEFORE_NAME)).child("WhatsApp");
        let name = name.child(measure.absolute().top_0().left_0().size_full());
        (!self.nameless.get()).then_some(name)
    }

    /// A layer over the whole row that finds out what has room in it. It comes after the strip
    /// with its `count` tabs, of which the one at `shown` shows.
    pub(super) fn measure(
        &self,
        count: usize,
        shown: Option<usize>,
        cx: &mut Context<WhatsAppView>,
    ) -> impl IntoElement + use<> {
        let (strip, view) = (self.clone(), cx.weak_entity());
        canvas(
            move |row: Bounds<Pixels>, _, cx| {
                if strip.fit(row.size.width, count, shown) {
                    cx.defer(move |cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The strip with its tabs.
    pub(super) fn draw(&self, tabs: Vec<AnyElement>, cx: &App) -> Div {
        let (at, most) = (self.scroll.offset().x, self.scroll.max_offset().x);
        let row = div()
            .id("whatsapp-tabs")
            .flex()
            .w_full()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .gap(px(18.0))
            .pt(px(3.0))
            .children(tabs);
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(row)
            .when(at < px(-0.5), |this| this.child(fade(270.0, cx).left_0()))
            .when(-at < most - px(0.5), |this| {
                this.child(fade(90.0, cx).right_0())
            })
    }

    /// Finds out whether the name has room in the `row` beside the tabs, and brings the tab that
    /// shows into sight. Says whether something has to be drawn again.
    fn fit(&self, row: Pixels, count: usize, shown: Option<usize>) -> bool {
        let strip = self.scroll.bounds();
        let (first, last) = (
            self.scroll.bounds_for_item(0),
            self.scroll.bounds_for_item(count.saturating_sub(1)),
        );
        let Some((first, last)) = first.zip(last) else {
            return false;
        };
        let tabs = last.right() - first.left();
        let goes = tabs + self.name.get() + px(BESIDE) > row;
        let nameless = self.nameless.replace(goes);
        let stands = shown.map(|at| (at, strip.size.width));
        if self.stood.replace(stands) == stands {
            return goes != nameless;
        }
        if let Some(tab) = shown.and_then(|at| self.scroll.bounds_for_item(at)) {
            let mut to = self.scroll.offset();
            let (left, right) = (strip.left() + px(FADE), strip.right() - px(FADE));
            if tab.right() + to.x > right {
                to.x = right - tab.right();
            }
            if tab.left() + to.x < left {
                to.x = left - tab.left();
            }
            let most = self.scroll.max_offset().x;
            to.x = to.x.max(-most).min(px(0.0));
            self.scroll.set_offset(to);
        }
        true
    }
}

/// The edge at which tabs fade into the ground of the row, clear at its start.
fn fade(angle: f32, cx: &App) -> Div {
    let ground = cx.theme().colors.bg;
    let clear = linear_color_stop(ground.opacity(0.0), 0.0);
    let full = linear_color_stop(ground, 1.0);
    let edge = div().absolute().top_0().bottom_0().w(px(FADE));
    edge.bg(linear_gradient(angle, clear, full))
}
