//! What an open part of a screen has to fill in.

use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{FlowPart, FlowPartKind, rules::flow::PartRule};
use gpui::{AnyElement, Context, Div, IntoElement, Window, div, prelude::*, px};

use super::{FlowForm, add::takes_files, words::of_part};
use crate::whatsapp::parts::{FormArea, FormCell, FormText, Tick, tick_box};

/// How high a text of several lines is.
const TEXT_HEIGHT: f32 = 84.0;

/// The screen and the part on it.
type Spot = (usize, usize);

impl FlowForm {
    /// The fields of a part, and what can be done with it.
    pub(super) fn part_body(
        &mut self,
        spot: Spot,
        part: &FlowPart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let rule = part.kind.rule();
        let fields = div()
            .grid()
            .grid_cols(4)
            .gap_x(px(16.0))
            .gap_y(px(12.0))
            .children(match part.kind {
                FlowPartKind::Image => Vec::new(),
                _ if rule.asks => self.question(spot, part, rule, window, cx),
                _ => vec![
                    self.text(spot, part.kind, rule, window, cx)
                        .into_any_element(),
                ],
            });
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
            .child(fields)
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

    /// The words of a heading or a text.
    fn text(
        &mut self,
        (screen, place): Spot,
        kind: FlowPartKind,
        rule: PartRule,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = of_part(screen, place, "ask");
        let most = rule.longest.unwrap_or_default();
        let field: AnyElement = match kind {
            FlowPartKind::Body | FlowPartKind::Caption => self
                .area(
                    &at,
                    |window, cx| FormArea::new(TEXT_HEIGHT, most, window, cx),
                    window,
                    cx,
                )
                .into_any_element(),
            _ => self.counted(&at, most, window, cx).into_any_element(),
        };
        self.cell("Text", &at).small().columns(4).child(field)
    }

    /// A field of one line that counts its letters.
    fn counted(
        &mut self,
        at: &str,
        most: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<FormText> {
        self.line(
            at,
            |window, cx| FormText::counted(most, window, cx),
            window,
            cx,
        )
    }

    /// The fields of a question.
    fn question(
        &mut self,
        spot: Spot,
        part: &FlowPart,
        rule: PartRule,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (screen, place) = spot;
        let at = of_part(screen, place, "ask");
        let label = self.counted(&at, rule.longest.unwrap_or_default(), window, cx);
        let only_in_chat = self.flow.answers_go_to.is_none();
        let (words, wide) = match part.kind {
            FlowPartKind::OptIn => ("Text to agree to", 4),
            FlowPartKind::ShortAnswer => ("Label", 2),
            _ if only_in_chat && !takes_files(part.kind) => ("Label", 4),
            _ => ("Label", 2),
        };
        let label = self.cell(words, &at).small().columns(wide).child(label);
        let mut cells = vec![label.into_any_element()];
        let column = self.column_field(spot, part, window, cx);
        cells.extend(column.map(IntoElement::into_any_element));
        cells
    }
}
