//! What an open part of a screen has to fill in.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::{
    AnswerKind, FlowPart, FlowPartKind,
    rules::flow::{LONGEST_HELPER, LONGEST_OPTION, PartRule},
};
use gpui::{AnyElement, Context, Div, IntoElement, Window, div, prelude::*, px};

use super::{
    FlowForm,
    add::takes_files,
    words::{in_rules, of_part},
};
use crate::whatsapp::parts::{FormArea, FormCell, FormText, MenuChoice, Tick, tick_box};

/// How high a text of several lines is.
const TEXT_HEIGHT: f32 = 84.0;
/// The most files that can be chosen for one question.
const MOST_OFFERED: u32 = 10;

/// What a short answer may be, as it is offered.
const ANSWERS: [(AnswerKind, &str); 6] = [
    (AnswerKind::Text, "Text"),
    (AnswerKind::Number, "Number"),
    (AnswerKind::Email, "Email"),
    (AnswerKind::Phone, "Phone"),
    (AnswerKind::Password, "Password"),
    (AnswerKind::Passcode, "Passcode"),
];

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
                FlowPartKind::Image => vec![self.picture_cell(spot, cx).into_any_element()],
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
        if part.kind == FlowPartKind::ShortAnswer {
            cells.push(self.takes(spot, part.takes, window, cx).into_any_element());
        }
        let column = self.column_field(spot, part, window, cx);
        cells.extend(column.map(IntoElement::into_any_element));
        if takes_files(part.kind) {
            let most = part.up_to.unwrap_or(1);
            cells.push(self.up_to(spot, most, window, cx).into_any_element());
        }
        if rule.helper {
            let at = of_part(screen, place, "helper");
            let field = self.counted(&at, LONGEST_HELPER, window, cx);
            let cell = self.cell("Helper text", &at).small().optional();
            cells.push(cell.columns(4).child(field).into_any_element());
        }
        if let Some(most) = rule.options {
            let count = part.options.len();
            cells.push(
                self.options(spot, count, most, window, cx)
                    .into_any_element(),
            );
        }
        cells
    }

    /// What a short answer may be.
    fn takes(
        &mut self,
        (screen, place): Spot,
        now: AnswerKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = of_part(screen, place, "takes");
        let name = |kind: AnswerKind| {
            let mut known = ANSWERS.iter();
            known
                .find(|(known, _)| *known == kind)
                .map_or("", |(_, name)| name)
        };
        let field = self.choice(
            &at,
            name(now).into(),
            move |this, _| {
                let now = this.part_of(screen, place).map(|part| part.takes);
                let choices = ANSWERS.iter().map(|(kind, name)| {
                    let choice = MenuChoice::new(*name, *name);
                    choice.chosen(Some(*kind) == now).into()
                });
                choices.collect()
            },
            move |this, key, cx| {
                let taken = ANSWERS.iter().find(|(_, name)| *name == key);
                if let Some(((kind, _), part)) = taken.zip(this.part_mut(screen, place)) {
                    part.takes = *kind;
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        self.cell("Type", &at).small().columns(1).child(field)
    }

    /// How many files they can add.
    fn up_to(
        &mut self,
        (screen, place): Spot,
        now: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = of_part(screen, place, "up_to");
        let field = self.choice(
            &at,
            now.to_string().into(),
            move |this, _| {
                let now = this.part_of(screen, place).and_then(|part| part.up_to);
                let choices = (1..=MOST_OFFERED).map(|most| {
                    let choice = MenuChoice::new(most.to_string(), most.to_string());
                    choice.chosen(Some(most) == now).into()
                });
                choices.collect()
            },
            move |this, key, cx| {
                if let Some(part) = this.part_mut(screen, place) {
                    part.up_to = key.parse().ok();
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        self.cell("Up to", &at).small().columns(1).child(field)
    }

    /// The options to choose from.
    fn options(
        &mut self,
        (screen, place): Spot,
        count: usize,
        most: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = of_part(screen, place, "options");
        let lines: Vec<_> = (0..count)
            .map(|option| {
                let line = self.counted(&format!("{at}.{option}"), LONGEST_OPTION, window, cx);
                line.update(cx, |line, cx| line.set_cross(count > 1, cx));
                line
            })
            .collect();
        let add = Button::new("add-option", "Add option")
            .quiet()
            .soft()
            .icon(icons::PLUS)
            .disabled(count >= most)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.add_option((screen, place), cx);
            }));
        self.cell("Options", &at).small().columns(4).child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.0))
                .children(lines.into_iter().map(|line| div().w_full().child(line)))
                .child(div().ml(px(-8.0)).child(add)),
        )
    }

    fn add_option(&mut self, (screen, place): Spot, cx: &mut Context<Self>) {
        let Some(part) = self.part_mut(screen, place) else {
            return;
        };
        part.options.push(String::new());
        let last = part.options.len() - 1;
        self.changed(cx);
        self.go_to(of_part(screen, place, &format!("options.{last}")), cx);
    }

    /// Takes the option away whose field is called `at`.
    pub(super) fn remove_option(&mut self, at: &str, cx: &mut Context<Self>) {
        let (Some((screen, place)), Some(option)) = (
            self.part.map(|place| (self.screen, place)),
            at.strip_prefix(in_rules(at))
                .and_then(|rest| rest.strip_prefix('.')?.parse::<usize>().ok()),
        ) else {
            return;
        };
        if let Some(part) = self.part_mut(screen, place)
            && part.options.len() > 1
            && option < part.options.len()
        {
            part.options.remove(option);
            self.changed(cx);
        }
    }
}
