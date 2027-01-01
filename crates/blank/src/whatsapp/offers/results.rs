//! How one template did: what became of its messages on each day, how it compares, and why some
//! did not arrive.

use std::rc::Rc;

use blank_protocol::{
    call,
    whatsapp::{
        Compared, Part, Reason, TemplateDay, TemplateFound, TemplateOf, TemplateResults as Results,
        TemplateResultsOf, WhatsAppNews,
    },
};
use blank_theme::ActiveTheme;
use blank_ui::{
    DayChart, PickChoice, Segmented, SegmentedEvent, TextStyles, icons, sizes::CORNER_CONTROL,
};
use blank_whatsapp::{Header, Money, Template};
use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, IntoElement, Render, SharedString, Stateful,
    Subscription, Task, Window, div, prelude::*, px, svg,
};

use super::compared::compared;
use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey, TemplateStart,
    chats::Files,
    links::one::read_shown_name,
    parts::{
        FormCell, Pictures,
        amount::{count, money, price, rough_cost},
        ask, form_page, form_section, phone_side,
        taps::{has_link, tap_words},
        template_phone,
        when::written_day,
        why_words,
    },
    templates::rows::percent,
};

/// The times that can be looked at, in days, and the one that is compared with others.
const TIMES: [(u32, &str); 3] = [
    (7, "Last 7 days"),
    (MONTH, "Last 30 days"),
    (90, "Last 90 days"),
];
const MONTH: u32 = 30;

/// A message longer than this is a long one.
const LONG: usize = 160;

/// One of the figures of a template.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Figure {
    Sent,
    Delivered,
    Read,
    Taps,
    Cost,
}

impl Figure {
    const ALL: [Self; 5] = [
        Self::Sent,
        Self::Delivered,
        Self::Read,
        Self::Taps,
        Self::Cost,
    ];

    fn of(self, day: &TemplateDay) -> u64 {
        match self {
            Self::Sent => day.sent,
            Self::Delivered => day.delivered,
            Self::Read => day.read,
            Self::Taps => day.tapped,
            Self::Cost => day.cost.try_into().unwrap_or_default(),
        }
    }

    /// This figure of all days together.
    fn sum(self, days: &[TemplateDay]) -> u64 {
        days.iter().map(|day| self.of(day)).sum()
    }
}

/// The results of one template.
pub struct TemplateResults {
    frame: Frame,
    template: TemplateKey,
    found: Option<TemplateFound>,
    business: String,
    pictures: Pictures,
    /// The choice of the time.
    time: Entity<Segmented>,
    /// What became of its messages in that time, and in the month that is compared.
    results: Option<Results>,
    month: Option<Results>,
    /// The figure that is shown day by day.
    shown: Figure,
    reading: [Option<Task<()>>; 4],
    _heard: [Subscription; 2],
}

impl TemplateResults {
    pub fn new(template: TemplateKey, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let fetched = cx.observe(&files, |_, _, cx| cx.notify());
        let time = cx.new(|cx| {
            let choices = TIMES.map(|(days, words)| PickChoice::new(days.to_string(), words));
            let time = Segmented::new(cx).with_choices(choices.to_vec());
            time.with_chosen(MONTH.to_string()).like_field().tall()
        });
        let picked = cx.subscribe(&time, |this, _, _: &SegmentedEvent, cx| {
            this.read_results(cx);
        });
        let mut this = Self {
            frame,
            template,
            found: None,
            business: String::new(),
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            time,
            results: None,
            month: None,
            shown: Figure::Delivered,
            reading: Default::default(),
            _heard: [fetched, picked],
        };
        this.read(cx);
        this
    }

    fn template_of(&self) -> TemplateOf {
        let TemplateKey { name, language } = self.template.clone();
        TemplateOf { name, language }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let name = read_shown_name(&self.frame, None, cx, |this: &mut Self, name, cx| {
            this.business = name;
            cx.notify();
        });
        let take = |this: &mut Self, found: Option<TemplateFound>, cx: &mut Context<Self>| {
            match found {
                Some(found) => this.found = Some(found),
                None => this.frame.back(cx),
            }
            cx.notify();
        };
        let found = ask::<call::WhatsAppTemplate, _>(&self.frame, self.template_of(), cx, take);
        let month = self.ask_results(MONTH, cx, |this, results| this.month = Some(results));
        [self.reading[0], self.reading[1], self.reading[2]] = [name, found, month];
        self.read_results(cx);
    }

    fn read_results(&mut self, cx: &mut Context<Self>) {
        let days = self
            .time
            .read(cx)
            .chosen()
            .and_then(|days| days.parse().ok());
        let days = days.unwrap_or(MONTH);
        self.reading[3] = self.ask_results(days, cx, |this, results| this.results = Some(results));
    }

    fn ask_results(
        &self,
        days: u32,
        cx: &mut Context<Self>,
        take: fn(&mut Self, Results),
    ) -> Option<Task<()>> {
        let template = self.template_of();
        let asked = TemplateResultsOf { template, days };
        ask::<call::WhatsAppTemplateResults, _>(&self.frame, asked, cx, move |this, came, cx| {
            take(this, came);
            cx.notify();
        })
    }
}

impl PlaceView for TemplateResults {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![self.time.clone().into_any_element()]
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let told = |part| news.parts.contains(&part);
        if told(Part::Templates) || told(Part::Campaigns) {
            self.read(cx);
        }
    }
}

impl TemplateResults {
    /// Every figure of the whole time. A click shows it day by day.
    fn figures(&self, results: &Results, template: &Template, cx: &mut Context<Self>) -> Div {
        let sum = |figure: Figure| figure.sum(&results.days);
        let (sent, delivered) = (sum(Figure::Sent), sum(Figure::Delivered));
        let tiles = Figure::ALL.map(|figure| {
            let value = sum(figure);
            let share = value as f64 / delivered.max(1) as f64;
            let (words, under) = match figure {
                Figure::Sent => ("Sent", None),
                Figure::Delivered => ("Delivered", (sent > 0).then(|| percent(delivered, sent))),
                Figure::Read => ("Read", Some(percent(value, delivered))),
                Figure::Taps => (tap_words(template), Some(format!("{:.1}%", share * 100.0))),
                Figure::Cost => {
                    let each = price(share.round() as i64, &results.currency);
                    ("Cost", Some(format!("{each} each")))
                }
            };
            let depends = !matches!(figure, Figure::Sent | Figure::Delivered);
            let under = under.filter(|_| !depends || delivered > 0);
            let value = match figure {
                Figure::Cost => cost(value as i64, &results.currency),
                _ => count(value),
            };
            self.tile(figure, words, value, under, cx)
        });
        div()
            .col_span(4)
            .grid()
            .grid_cols(5)
            .gap(px(8.0))
            .children(tiles)
    }

    fn tile(
        &self,
        figure: Figure,
        words: &'static str,
        value: String,
        under: Option<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let is_shown = self.shown == figure;
        let small = || {
            div()
                .h(px(16.0))
                .text_meta()
                .line_height(px(16.0))
                .text_color(colors.soft)
                .truncate()
        };
        // The thicker line of the figure that is shown lies inside of its box.
        let inner = div()
            .absolute()
            .inset_0()
            .rounded(px(CORNER_CONTROL - 1.0))
            .border_1()
            .border_color(colors.main);
        div()
            .id(words)
            .relative()
            .min_w_0()
            .pt(px(9.0))
            .px(px(12.0))
            .pb(px(8.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(if is_shown { colors.main } else { colors.edge })
            .bg(colors.field)
            .cursor_pointer()
            .when(!is_shown, |tile| {
                tile.hover(|style| style.border_color(colors.mark))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shown = figure;
                cx.notify();
            }))
            .when(is_shown, |tile| tile.child(inner))
            .child(small().child(words))
            .child(
                div()
                    .text_size(px(17.0))
                    .line_height(px(24.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value),
            )
            .child(small().children(under))
    }

    /// The figure that is shown, day by day.
    fn by_day(&self, results: &Results) -> Div {
        let currency = results.currency.clone();
        let is_cost = self.shown == Figure::Cost;
        let unit = Money::of(1.0, &currency).map_or(1, |unit| unit.amount);
        let unit = if is_cost { unit.max(1) as f64 } else { 1.0 };
        let days = results.days.iter().map(|day| {
            let value = self.shown.of(day) as f64 / unit;
            (written_day(&day.day).into(), value)
        });
        let chart = DayChart::new(
            "results-by-day",
            days.collect(),
            move |value| match is_cost {
                true => cost((value * unit).round() as i64, &currency),
                false => count(value as u64),
            },
        );
        div().col_span(4).child(chart)
    }

    /// Why messages did not arrive.
    fn not_delivered(&self, reasons: &[Reason], cx: &App) -> FormCell {
        let colors = cx.theme().colors;
        let cell = FormCell::new("Not delivered");
        if reasons.is_empty() {
            let words = div().mt(px(6.0)).text_color(colors.soft);
            return cell.child(words.child("It reached everyone."));
        }
        let rows = reasons.iter().enumerate().map(|(at, reason)| {
            let icon = svg().data(icons::CIRCLE_ALERT).flex_none().size(px(14.0));
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .h(px(if at == 0 { 31.0 } else { 32.0 }))
                .px(px(11.0))
                .when(at > 0, |row| row.border_t_1().border_color(colors.line))
                .child(icon.text_color(colors.bad))
                .child(div().flex_1().child(why_words(reason.why)))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(count(reason.count)),
                )
        });
        let rows = div()
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(colors.line)
            .bg(colors.bg)
            .overflow_hidden()
            .children(rows);
        cell.child(rows)
    }

    /// What Meta suggests for a template that does worse than the best ones, with the way to
    /// change it.
    fn suggested(&self, compares: &Compared, template: &Template, cx: &App) -> Option<Div> {
        let month = self.month.as_ref()?;
        let delivered = Figure::Delivered.sum(&month.days).max(1) as f64;
        let share = |figure: Figure| figure.sum(&month.days) as f64 * 100.0 / delivered;
        let read = share(Figure::Read).round();
        if read >= compares.read && share(Figure::Taps) >= compares.tapped {
            return None;
        }
        let shows = matches!(
            template.header,
            Header::Image { .. } | Header::Video { .. } | Header::Gif { .. }
        );
        let can = [
            (!shows, "Add a picture or a video at the top."),
            (!has_link(template), "Add a button with a link."),
            (
                template.body.chars().count() > LONG,
                "Make the message shorter.",
            ),
        ];
        let can = can.into_iter().filter(|(can, _)| *can).take(2);
        let can: Vec<Div> = can
            .map(|(_, words)| div().line_height(px(19.0)).child(words))
            .collect();
        if can.is_empty() {
            return None;
        }
        let start = TemplateStart::Edit(self.template.clone());
        let edit = self.frame.opens(
            "results-edit",
            "Edit template",
            Place::TemplateForm { start },
        );
        Some(
            div()
                .mt(px(10.0))
                .text_color(cx.theme().colors.ink)
                .child(
                    div()
                        .mb(px(3.0))
                        .text_button()
                        .line_height(px(20.0))
                        .child("Meta suggests"),
                )
                .children(can)
                .child(div().flex().mt(px(9.0)).child(edit.plain())),
        )
    }
}

/// What messages cost, to the whole unit from ten on.
fn cost(smallest: i64, currency: &str) -> String {
    match smallest {
        0 => money(0, currency).trim().to_string(),
        smallest => rough_cost(smallest, currency),
    }
}

impl Render for TemplateResults {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let (Some(found), Some(results)) = (&self.found, &self.results) else {
            return row;
        };
        let template = &found.template;
        let by_day = form_section(true, cx)
            .child(self.figures(results, template, cx))
            .child(self.by_day(results));
        let month = self.month.as_ref().map(|month| {
            let sum = |figure: Figure| figure.sum(&month.days);
            let figures = [Figure::Delivered, Figure::Read, Figure::Taps].map(sum);
            let others = month.compared.as_ref();
            let taps: SharedString = tap_words(template).into();
            compared(figures, taps, others, cx)
                .children(others.and_then(|others| self.suggested(others, template, cx)))
        });
        let why = form_section(false, cx)
            .child(div().col_span(2).min_w_0().children(month))
            .child(self.not_delivered(&results.not_delivered, cx));
        let business = self.business.clone();
        let phone = template_phone(
            "results-phone",
            business,
            template,
            Some(&self.pictures),
            cx,
        );
        row.child(form_page().child(by_day).child(why))
            .child(phone_side(phone, cx))
    }
}
