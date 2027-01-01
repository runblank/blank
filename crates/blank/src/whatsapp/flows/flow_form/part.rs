//! What an open part of a screen has to fill in.

use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{FlowPart, FlowPartKind};
use gpui::{Context, Div, IntoElement, Window, div, prelude::*, px};

use super::FlowForm;
use crate::whatsapp::parts::{Tick, tick_box};

/// The screen and the part on it.
type Spot = (usize, usize);

impl FlowForm {
    /// What can be done with a part.
    pub(super) fn part_body(
        &mut self,
        spot: Spot,
        part: &FlowPart,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let rule = part.kind.rule();
        let (_, place) = spot;
        let remove = Button::new("remove-part", "Remove").quiet().red();
        let remove = remove.on_click(cx.listener(move |this, _, _, cx| {
            this.remove_part(place, cx);
        }));
        let must = rule.asks && part.kind != FlowPartKind::OptIn;
        let must = must.then(|| self.must(spot, part.must, cx));
        div()
            .pt(px(12.0))
            .pr(px(14.0))
            .pb(px(10.0))
            .pl(px(28.0))
            .border_t_1()
            .border_color(cx.theme().colors.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .mt(px(12.0))
                    .children(must)
                    .child(div().flex_1())
                    .child(div().mr(px(-8.0)).child(remove)),
            )
    }

    /// Whether they can go on without an answer.
    fn must(
        &self,
        (screen, place): Spot,
        must: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tick = if must { Tick::Ticked } else { Tick::Empty };
        div()
            .id("part-must")
            .flex()
            .items_center()
            .gap(px(9.0))
            .h(px(26.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(part) = this.part_mut(screen, place) {
                    part.must = !part.must;
                    this.changed(cx);
                }
            }))
            .child(tick_box(tick, cx))
            .child("Required")
    }
}
