use blank_whatsapp::{AnswerKind, FileRef, Flow, FlowPart, FlowPartKind, FlowScreen};
use gpui::{
    AnyElement, App, Div, Focusable, FontWeight, HighlightStyle, StyledText, Svg, Window, div,
    prelude::*,
};

use super::{
    brush::Brush,
    bubble::{Bubble, button},
    colors,
    phone::icon,
    sheet::{green_button, ring},
    touched::{Answer, Field, FieldKind, Place},
};
use crate::icons;

/// A question that can be left out, in WhatsApp's words.
const OPTIONAL: &str = " (optional)";

impl Brush {
    /// Goes to a screen of the flow, or back to the chat.
    fn go_to(&self, screen: Option<usize>, window: &mut Window, cx: &mut App) {
        match &self.on_screen {
            Some(act) => act(screen, window, cx),
            None => self.touched.update(cx, |touched, cx| {
                touched.screen = screen;
                cx.notify();
            }),
        }
    }

    /// The button under a message that opens the flow.
    pub(super) fn flow_button(&self, words: &str) -> AnyElement {
        let button = button(Some(icons::FILE_TEXT), words, self.zoom);
        if self.flow.is_none() {
            return button.into_any_element();
        }
        let brush = self.clone();
        let id = format!("opens-flow-{}", self.message);
        self.taps(id, button, move |window, cx| {
            brush.go_to(Some(0), window, cx);
        })
        .into_any_element()
    }

    fn give(&self, place: Place, answer: Answer, cx: &mut App) {
        self.touched
            .update(cx, |touched, cx| touched.give(place, answer, cx));
    }
}

/// A screen of a flow, over the chat.
pub(super) fn flow_screen(
    flow: &Flow,
    at: usize,
    brush: &Brush,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let zoom = brush.zoom;
    let screen = flow.screens.get(at)?;
    let parts: Vec<AnyElement> = screen
        .parts
        .iter()
        .enumerate()
        .map(|(place, one)| part(one, (at, place), brush, window, cx))
        .collect();
    let panel = div()
        .absolute()
        .top(zoom.px(46.0))
        .bottom_0()
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .rounded_t(zoom.px(14.0))
        .rounded_b(zoom.px(31.0))
        .bg(colors::paper())
        .child(head(screen, brush))
        .child(
            div()
                .id(("flow-screen", at))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(zoom.px(14.0))
                .pt(zoom.px(4.0))
                .px(zoom.px(14.0))
                .pb(zoom.px(10.0))
                .children(parts),
        )
        .child(foot(flow, at, brush, cx));
    Some(
        div()
            .absolute()
            .inset_0()
            .rounded(zoom.px(31.0))
            .bg(colors::dim())
            .occlude()
            .child(panel)
            .into_any_element(),
    )
}

/// The title of a screen, with the cross that closes the flow.
fn head(screen: &FlowScreen, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let closes = brush.clone();
    let cross = div().child(icon(icons::X, 18.0, colors::icon(), zoom));
    let title = if screen.title.is_empty() {
        "Screen title"
    } else {
        &screen.title
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .h(zoom.px(46.0))
        .px(zoom.px(12.0))
        .child(brush.taps("flow-cross", cross, move |window, cx| {
            closes.go_to(None, window, cx);
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .mr(zoom.px(18.0))
                .truncate()
                .text_center()
                .text_size(zoom.px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
}

/// The button of a screen, which waits for the answers the screen needs, and who asks.
fn foot(flow: &Flow, at: usize, brush: &Brush, cx: &App) -> Div {
    let zoom = brush.zoom;
    let Some(screen) = flow.screens.get(at) else {
        return div();
    };
    let words = if screen.button.is_empty() {
        "Continue"
    } else {
        &screen.button
    };
    let ready = screen.parts.iter().enumerate().all(|(place, part)| {
        !part.must || !is_question(part.kind) || answered(part, (at, place), brush, cx)
    });
    let last = at + 1 >= flow.screens.len();
    let goes = brush.clone();
    let button = green_button(words.to_owned(), zoom);
    let button = if ready {
        brush
            .taps("flow-button", button, move |window, cx| {
                if last {
                    goes.touched
                        .update(cx, |touched, _| touched.answered = true);
                }
                goes.go_to((!last).then_some(at + 1), window, cx);
            })
            .into_any_element()
    } else {
        button
            .bg(colors::line())
            .text_color(colors::hint())
            .into_any_element()
    };
    let by = format!("Managed by {}. ", brush.business);
    let more = by.len()..by.len() + "Learn more".len();
    div()
        .flex_none()
        .pt(zoom.px(8.0))
        .px(zoom.px(14.0))
        .pb(zoom.px(12.0))
        .child(button)
        .child(
            div()
                .mt(zoom.px(7.0))
                .text_center()
                .text_size(zoom.px(11.0))
                .line_height(zoom.px(14.0))
                .text_color(colors::soft())
                .child(
                    StyledText::new(format!("{by}Learn more")).with_highlights([(
                        more,
                        HighlightStyle {
                            color: Some(colors::go()),
                            font_weight: Some(FontWeight::MEDIUM),
                            ..HighlightStyle::default()
                        },
                    )]),
                ),
        )
}

fn is_question(kind: FlowPartKind) -> bool {
    !matches!(
        kind,
        FlowPartKind::LargeHeading
            | FlowPartKind::SmallHeading
            | FlowPartKind::Body
            | FlowPartKind::Caption
            | FlowPartKind::Image
    )
}

fn field_kind(part: &FlowPart) -> Option<FieldKind> {
    match part.kind {
        FlowPartKind::Paragraph => Some(FieldKind::Lines),
        FlowPartKind::ShortAnswer => Some(match part.takes {
            AnswerKind::Password | AnswerKind::Passcode => FieldKind::Hidden,
            _ => FieldKind::Line,
        }),
        _ => None,
    }
}

fn answered(part: &FlowPart, place: Place, brush: &Brush, cx: &App) -> bool {
    let touched = brush.touched.read(cx);
    if field_kind(part).is_some() {
        return touched.written(place, cx);
    }
    match touched.answer(place) {
        None => false,
        Some(Answer::Options(chosen)) => !chosen.is_empty(),
        Some(Answer::Yes(yes)) => *yes,
        Some(Answer::Day(_) | Answer::Files(_)) => true,
    }
}

/// One part of a screen.
fn part(
    part: &FlowPart,
    place: Place,
    brush: &Brush,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let zoom = brush.zoom;
    let or = |instead: &'static str| {
        if part.ask.is_empty() {
            instead.to_owned()
        } else {
            part.ask.clone()
        }
    };
    let text = |words: String, size: f32, line: f32| {
        div()
            .text_size(zoom.px(size))
            .line_height(zoom.px(line))
            .child(words)
    };
    let drawn = match part.kind {
        FlowPartKind::LargeHeading => {
            text(or("Large heading"), 18.0, 23.0).font_weight(FontWeight::SEMIBOLD)
        }
        FlowPartKind::SmallHeading => {
            text(or("Small heading"), 15.0, 20.0).font_weight(FontWeight::SEMIBOLD)
        }
        FlowPartKind::Body => text(or("Body"), 13.0, 18.0),
        FlowPartKind::Caption => text(or("Caption"), 11.5, 15.0).text_color(colors::soft()),
        FlowPartKind::Image => picture(&part.ask, brush),
        FlowPartKind::ShortAnswer | FlowPartKind::Paragraph => {
            written(part, place, brush, window, cx)
        }
        FlowPartKind::DatePicker | FlowPartKind::Calendar => day(part, place, brush, cx),
        FlowPartKind::Dropdown => dropdown(part, place, brush, cx),
        FlowPartKind::SingleChoice | FlowPartKind::MultipleChoice => {
            choices(part, place, brush, cx)
        }
        FlowPartKind::OptIn => opt_in(or("Label"), place, brush, cx),
        FlowPartKind::Photos | FlowPartKind::Documents => files(part, place, brush, cx),
    };
    div().flex_none().child(drawn).into_any_element()
}

/// The words of a question, and that it can be left out.
fn question(part: &FlowPart) -> String {
    let ask = if part.ask.is_empty() {
        "Label"
    } else {
        &part.ask
    };
    format!("{ask}{}", if part.must { "" } else { OPTIONAL })
}

/// A question above its answers.
fn question_above(part: &FlowPart, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let words = question(part);
    let quiet = if part.must { 0 } else { OPTIONAL.len() };
    let quiet = words.len() - quiet..words.len();
    div()
        .mb(zoom.px(2.0))
        .text_size(zoom.px(13.5))
        .line_height(zoom.px(18.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(StyledText::new(words).with_highlights([(
            quiet,
            HighlightStyle {
                color: Some(colors::soft()),
                font_weight: Some(FontWeight::NORMAL),
                ..HighlightStyle::default()
            },
        )]))
}

fn picture(path: &str, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let file = FileRef {
        path: (!path.is_empty()).then(|| path.to_owned()),
        ..FileRef::default()
    };
    let high = match brush.source(Some(&file)) {
        Some(_) => 120.0,
        None => 110.0,
    };
    brush
        .picture(Some(&file), (8.0, 8.0), 16.0)
        .h(zoom.px(high))
}

/// A box with its question in it, which gets small above the answer once there is one.
fn answer_box(part: &FlowPart, has: bool, lit: bool, high: f32, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let label = div()
        .absolute()
        .left(zoom.px(11.0))
        .right(zoom.px(34.0))
        .truncate()
        .text_color(colors::soft())
        .map(|label| {
            if has || lit {
                label
                    .top(zoom.px(4.0))
                    .text_size(zoom.px(10.5))
                    .line_height(zoom.px(14.0))
            } else {
                label.top(zoom.px(13.0)).line_height(zoom.px(18.0))
            }
        })
        .child(question(part));
    div()
        .relative()
        .flex()
        .h(zoom.px(high))
        .px(zoom.px(11.0))
        .border(zoom.px(1.0))
        .border_color(if lit {
            colors::go()
        } else {
            colors::field_line()
        })
        .rounded(zoom.px(9.0))
        .text_size(zoom.px(13.5))
        .line_height(zoom.px(16.0))
        .child(label)
}

/// A box with what helps to answer under it.
fn with_helper(answer: impl IntoElement, part: &FlowPart, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    div().child(answer).when(!part.helper.is_empty(), |answer| {
        answer.child(
            div()
                .mt(zoom.px(4.0))
                .mx(zoom.px(11.0))
                .text_size(zoom.px(11.5))
                .line_height(zoom.px(15.0))
                .text_color(colors::soft())
                .child(part.helper.clone()),
        )
    })
}

/// A question answered by writing.
fn written(part: &FlowPart, place: Place, brush: &Brush, window: &mut Window, cx: &mut App) -> Div {
    let zoom = brush.zoom;
    let kind = field_kind(part).unwrap_or(FieldKind::Line);
    let field = brush
        .touched
        .update(cx, |touched, cx| touched.field(place, kind, window, cx));
    let has = brush.touched.read(cx).written(place, cx);
    let (focus, high, field) = match field {
        Field::Line(field) => (field.focus_handle(cx), 46.0, field.into_any_element()),
        Field::Lines(field) => (field.focus_handle(cx), 76.0, field.into_any_element()),
    };
    let lit = focus.is_focused(window);
    let answer = answer_box(part, has, lit, high, brush)
        .id(("flow-field", place.1))
        .on_click(move |_, window, cx| focus.focus(window, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .pt(zoom.px(if high > 50.0 { 18.0 } else { 13.0 }))
                .child(field),
        );
    with_helper(answer, part, brush)
}

/// A box that is tapped and shows what was chosen.
fn chosen_box(
    part: &FlowPart,
    chosen: Option<String>,
    drawing: &[u8],
    place: Place,
    brush: &Brush,
    act: impl Fn(&Brush, &mut App) + 'static,
) -> Div {
    let zoom = brush.zoom;
    let acts = brush.clone();
    let sign = icon(drawing, 17.0, colors::icon(), zoom);
    let answer = answer_box(part, chosen.is_some(), false, 46.0, brush)
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pt(zoom.px(13.0))
                .children(chosen),
        )
        .child(sign);
    let id = format!("flow-part-{}", place.1);
    with_helper(
        brush.taps(id, answer, move |_, cx| act(&acts, cx)),
        part,
        brush,
    )
}

/// A day. Each tap takes the next one, beginning four days from now.
fn day(part: &FlowPart, place: Place, brush: &Brush, cx: &App) -> Div {
    let now = match brush.touched.read(cx).answer(place) {
        Some(Answer::Day(day)) => Some(*day),
        _ => None,
    };
    let words = now.zip(brush.words).map(|(day, words)| (words.day)(day));
    chosen_box(
        part,
        words,
        icons::CALENDAR,
        place,
        brush,
        move |brush, cx| {
            brush.give(place, Answer::Day(now.unwrap_or(3) + 1), cx);
        },
    )
}

/// A list to choose from. Each tap takes the next option.
fn dropdown(part: &FlowPart, place: Place, brush: &Brush, cx: &App) -> Div {
    let now = match brush.touched.read(cx).answer(place) {
        Some(Answer::Options(chosen)) => chosen.first().copied(),
        _ => None,
    };
    let words = now.and_then(|now| part.options.get(now)).cloned();
    let next = now.map_or(0, |now| now + 1) % part.options.len().max(1);
    chosen_box(
        part,
        words,
        icons::CHEVRON_DOWN,
        place,
        brush,
        move |brush, cx| brush.give(place, Answer::Options(vec![next]), cx),
    )
}

/// A row with words and the mark that chooses it.
fn choice(words: String, mark: impl IntoElement, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    div()
        .flex()
        .items_center()
        .gap(zoom.px(10.0))
        .min_h(zoom.px(36.0))
        .py(zoom.px(7.0))
        .border_b(zoom.px(1.0))
        .border_color(colors::row_line())
        .text_size(zoom.px(13.5))
        .child(div().flex_1().min_w_0().child(words))
        .child(mark)
}

/// The mark of one among several that can be chosen together.
fn square(on: bool, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let check: Option<Svg> = on.then(|| icon(icons::CHECK, 12.0, colors::paper(), zoom));
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(zoom.px(18.0))
        .rounded(zoom.px(4.0))
        .border(zoom.px(1.5))
        .border_color(if on { colors::go() } else { colors::ring() })
        .when(on, |square| square.bg(colors::go()))
        .children(check)
}

fn choices(part: &FlowPart, place: Place, brush: &Brush, cx: &App) -> Div {
    let zoom = brush.zoom;
    let several = part.kind == FlowPartKind::MultipleChoice;
    let chosen = match brush.touched.read(cx).answer(place) {
        Some(Answer::Options(chosen)) => chosen.clone(),
        _ => Vec::new(),
    };
    let rows = part.options.iter().enumerate().map(|(row, words)| {
        let on = chosen.contains(&row);
        let mark = match (several, on) {
            (true, on) => square(on, brush),
            (false, true) => ring(zoom)
                .size(zoom.px(18.0))
                .border(zoom.px(5.5))
                .border_color(colors::go()),
            (false, false) => ring(zoom).size(zoom.px(18.0)),
        };
        let words = if words.is_empty() {
            format!("Option {}", row + 1)
        } else {
            words.clone()
        };
        let mut next = if several { chosen.clone() } else { Vec::new() };
        if several && on {
            next.retain(|one| *one != row);
        } else {
            next.push(row);
        }
        let gives = brush.clone();
        brush.taps(
            format!("flow-option-{}-{row}", place.1),
            choice(words, mark, brush),
            move |_, cx| gives.give(place, Answer::Options(next.clone()), cx),
        )
    });
    div().child(question_above(part, brush)).children(rows)
}

fn opt_in(words: String, place: Place, brush: &Brush, cx: &App) -> Div {
    let on = matches!(
        brush.touched.read(cx).answer(place),
        Some(Answer::Yes(true))
    );
    let gives = brush.clone();
    div().child(brush.taps(
        format!("flow-part-{}", place.1),
        choice(words, square(on, brush), brush),
        move |_, cx| gives.give(place, Answer::Yes(!on), cx),
    ))
}

/// The button that adds photos or documents. Each tap adds one, until there are as many as
/// can be.
fn files(part: &FlowPart, place: Place, brush: &Brush, cx: &App) -> Div {
    let zoom = brush.zoom;
    let photos = part.kind == FlowPartKind::Photos;
    let count = match brush.touched.read(cx).answer(place) {
        Some(Answer::Files(count)) => *count,
        _ => 0,
    };
    let words = match (photos, count) {
        (true, 0) => "Add photos".to_owned(),
        (true, 1) => "1 photo".to_owned(),
        (true, count) => format!("{count} photos"),
        (false, 0) => "Add documents".to_owned(),
        (false, 1) => "1 document".to_owned(),
        (false, count) => format!("{count} documents"),
    };
    let drawing = if photos {
        icons::CAMERA
    } else {
        icons::FILE_TEXT
    };
    let add = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(zoom.px(8.0))
        .h(zoom.px(38.0))
        .mt(zoom.px(4.0))
        .border(zoom.px(1.0))
        .border_color(colors::field_line())
        .rounded(zoom.px(19.0))
        .text_color(colors::go())
        .text_size(zoom.px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(drawing, 16.0, colors::go(), zoom))
        .child(words);
    let next = count % part.up_to.unwrap_or(1).max(1) + 1;
    let gives = brush.clone();
    div().child(question_above(part, brush)).child(brush.taps(
        format!("flow-part-{}", place.1),
        add,
        move |_, cx| gives.give(place, Answer::Files(next), cx),
    ))
}

/// The person's own message after they sent a flow.
pub(super) fn response_sent(brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    Bubble::new(zoom)
        .mine()
        .part(
            div()
                .flex()
                .items_center()
                .gap(zoom.px(6.0))
                .pt(zoom.px(7.0))
                .px(zoom.px(9.0))
                .font_weight(FontWeight::BOLD)
                .child(icon(icons::CHECK, 15.0, colors::go(), zoom))
                .child("Response sent"),
        )
        .draw()
}
