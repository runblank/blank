//! The Insights tab: messages, cost and calls in figures.

mod choices;
mod figure;
mod file;
mod money;
mod tables;

use blank_protocol::{
    call,
    whatsapp::{Insights, InsightsOf, Part, Stretch, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, DayChart, TextStyles, icons};
use gpui::{
    AnyElement, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use choices::{Choices, ChoicesEvent};
use figure::{Figure, unit_of};

use crate::{
    cloud_time::month_name,
    whatsapp::{
        Frame, InsightsPart, Place, PlaceView,
        parts::{Notice, NoticeSign, ask, day_read, figure_tile, when::written_day},
        write::send::did_not_work,
    },
};

/// The figures of all numbers.
pub struct InsightsView {
    frame: Frame,
    part: InsightsPart,
    /// It needs a window, so it is made when it is first drawn.
    choices: Option<(Entity<Choices>, Subscription)>,
    /// What was asked for, and the figures that came.
    found: Option<(InsightsOf, Insights)>,
    /// The figure of each part that is shown over time.
    shown: [Figure; 3],
    /// The file could not be saved.
    failed: bool,
    reading: Option<Task<()>>,
    saving: Option<Task<()>>,
    _standing: Option<Subscription>,
}

/// What each part shows over time at first.
const FIRST: [Figure; 3] = [Figure::Sent, Figure::Total, Figure::Calls];

impl InsightsView {
    pub fn new(part: InsightsPart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store();
        let standing = store.map(|store| cx.observe(store, |this, _, cx| this.meet_standing(cx)));
        Self {
            frame,
            part,
            choices: None,
            found: None,
            shown: FIRST,
            failed: false,
            reading: None,
            saving: None,
            _standing: standing,
        }
    }

    fn choices(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Choices> {
        if let Some((choices, _)) = &self.choices {
            return choices.clone();
        }
        let choices = cx.new(|cx| Choices::new(self.part, window, cx));
        let heard = cx.subscribe(&choices, |this, _, event, cx| match event {
            ChoicesEvent::Part(part) => {
                this.part = *part;
                this.failed = false;
                cx.notify();
            }
            ChoicesEvent::Changed => this.read(cx),
        });
        self.choices = Some((choices.clone(), heard));
        self.meet_standing(cx);
        self.read(cx);
        choices
    }

    /// Takes which numbers there are, and how the money at Meta stands.
    fn meet_standing(&mut self, cx: &mut Context<Self>) {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let names = standing.map(|now| now.numbers.iter().map(|one| one.name.clone()).collect());
        let names: Option<Vec<String>> = names;
        if let (Some((choices, _)), Some(names)) = (&self.choices, names) {
            choices.update(cx, |choices, cx| choices.set_numbers(&names, cx));
        }
        cx.notify();
    }

    /// What the choices ask for.
    fn asked(&self, cx: &Context<Self>) -> Option<InsightsOf> {
        let (choices, _) = self.choices.as_ref()?;
        let first_day = self.found.as_ref().map(|(_, found)| &found.first_day);
        let first_day = first_day.and_then(|day| day_read(day));
        Some(choices.read(cx).asked(first_day, cx))
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = self.asked(cx) else {
            return;
        };
        self.failed = false;
        let of = asked.clone();
        self.reading =
            ask::<call::WhatsAppInsights, _>(&self.frame, asked, cx, |this, came, cx| {
                this.take(of, came, cx);
            });
    }

    fn take(&mut self, asked: InsightsOf, came: Insights, cx: &mut Context<Self>) {
        let begins = |of: &Insights| of.first_day.clone();
        let other_begin = self.found.as_ref().map(|(_, old)| begins(old)) != Some(begins(&came));
        if let Some((choices, _)) = &self.choices {
            choices.update(cx, |choices, cx| choices.set_countries(&came.countries, cx));
        }
        self.found = Some((asked, came));
        // Only now it is known how far back the figures go.
        let is_same = self.found.as_ref().map(|(asked, _)| asked) == self.asked(cx).as_ref();
        if other_begin && !is_same {
            self.read(cx);
        }
        cx.notify();
    }

    fn download(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = self.asked(cx) else {
            return;
        };
        let asked = InsightsOf {
            by: Stretch::Day,
            each: true,
            ..asked
        };
        let saved = file::save(&self.frame, self.part, asked, cx);
        self.failed = false;
        self.saving = Some(cx.spawn(async move |this, cx| {
            let saved = saved.await;
            this.update(cx, |this, cx| {
                this.failed = !saved;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl PlaceView for InsightsView {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let button = Button::new("insights-download", "Download")
            .plain()
            .icon(icons::DOWNLOAD);
        vec![
            button
                .on_click(cx.listener(|this, _, _, cx| this.download(cx)))
                .into_any_element(),
        ]
    }

    /// The tab of the title row shows everything from its start again.
    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        let Place::Insights { part } = place else {
            return;
        };
        self.part = *part;
        self.shown = FIRST;
        if let Some((choices, _)) = &self.choices {
            choices.update(cx, |choices, cx| choices.reset(*part, cx));
        }
        self.read(cx);
        cx.notify();
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Insights) {
            self.read(cx);
        }
    }
}

impl InsightsView {
    /// The figures of the part that are known. What something cost isn't when somebody else
    /// pays.
    fn figures(&self, insights: &Insights) -> Vec<Figure> {
        let figures = Figure::of_part(self.part).iter().copied();
        figures
            .filter(|figure| !(insights.others_pay && figure.is_cost()))
            .collect()
    }

    /// The figure that is shown over time.
    fn shown(&self, insights: &Insights) -> Option<Figure> {
        let figures = self.figures(insights);
        let shown = self.shown[self.part as usize];
        let shown = Some(shown).filter(|shown| figures.contains(shown));
        shown.or_else(|| figures.first().copied())
    }

    /// Every figure of the whole time. A click shows it over time.
    fn tiles(&self, insights: &Insights, cx: &mut Context<Self>) -> Div {
        let (part, shown) = (self.part as usize, self.shown(insights));
        let tiles = self.figures(insights).into_iter().map(|figure| {
            let value = figure.whole(&insights.total, &insights.currency);
            let under = figure.under(&insights.total);
            let is_shown = shown == Some(figure);
            let tile = figure_tile(figure.words(), value, under, is_shown, cx);
            tile.on_click(cx.listener(move |this, _, _, cx| {
                this.shown[part] = figure;
                cx.notify();
            }))
        });
        let tiles: Vec<_> = tiles.collect();
        div()
            .flex_none()
            .grid()
            .grid_cols(Figure::of_part(self.part).len() as u16)
            .gap(px(8.0))
            .children(tiles)
    }

    /// The figure that is shown, over time.
    fn chart(&self, of: &InsightsOf, insights: &Insights) -> Option<Div> {
        let figure = self.shown(insights)?;
        let currency = insights.currency.clone();
        let unit = unit_of(&currency);
        let days = insights.days.iter().map(|(day, figures)| {
            let name = match of.by {
                Stretch::Month => written_month(day),
                Stretch::Day | Stretch::Week => written_day(day),
            };
            (SharedString::from(name), figure.of(figures, unit))
        });
        let chart = DayChart::new("insights-chart", days.collect(), move |value| {
            figure.written(value, unit, &currency)
        });
        let chart = chart.height(164.0);
        Some(div().flex_none().mt(px(10.0)).mb(px(18.0)).child(chart))
    }

    /// What has to be known before the figures.
    fn notices(&self, insights: &Insights, cx: &Context<Self>) -> Vec<Notice> {
        let first_day = day_read(&insights.first_day);
        let forgotten = first_day.is_some_and(|first_day| {
            let choices = self.choices.as_ref();
            choices.is_some_and(|(choices, _)| choices.read(cx).begins_before(first_day, cx))
        });
        let failed = self.failed.then(|| Notice::new(did_not_work().why));
        let forgotten = forgotten.then(|| {
            let day = written_day(&insights.first_day).replacen(' ', "\u{a0}", 1);
            let words = format!("Meta keeps these numbers for 12 months, so they start on {day}.");
            Notice::new(words).sign(NoticeSign::Clock)
        });
        let others_pay = insights.others_pay && self.part == InsightsPart::Cost;
        let others_pay = others_pay.then(|| {
            let words = "Somebody else pays Meta for this account, so the cost isn't known here.";
            Notice::new(words).calm()
        });
        let all = failed.into_iter().chain(forgotten).chain(others_pay);
        all.collect()
    }
}

/// A month by its first day, such as `December 2026`.
fn written_month(day: &str) -> String {
    day_read(day).map_or(day.to_string(), |day| {
        format!("{} {}", month_name(day.month), day.year)
    })
}

impl Render for InsightsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = self.choices(window, cx);
        let page = div().flex().flex_col().size_full().child(choices);
        let Some((of, insights)) = &self.found else {
            return page;
        };
        let is_cost = self.part == InsightsPart::Cost;
        let notices = self.notices(insights, cx).into_iter();
        let notices = notices.map(|notice| div().flex_none().mb(px(12.0)).child(notice));
        let notices: Vec<Div> = notices.collect();
        let money = is_cost.then(|| money::left(insights.balance.as_ref(), &self.frame, cx));
        let rounds = (is_cost && !insights.others_pay).then(|| {
            div()
                .mt(px(14.0))
                .text_body()
                .text_color(cx.theme().colors.soft)
                .child("Meta rounds these numbers, so your invoice may be slightly different.")
        });
        let knows_any = self.shown(insights).is_some();
        let tiles = knows_any.then(|| self.tiles(insights, cx));
        page.child(
            div()
                .id("insights")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pt(px(4.0))
                .px(px(26.0))
                .pb(px(22.0))
                .text_color(cx.theme().colors.ink)
                .children(notices)
                .children(money.flatten())
                .children(tiles)
                .children(self.chart(of, insights))
                .child(tables::tables(self.part, insights, cx))
                .children(rounds),
        )
    }
}
