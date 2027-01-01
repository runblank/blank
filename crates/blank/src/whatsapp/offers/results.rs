//! How one template did: why some of its messages did not arrive.

use std::rc::Rc;

use blank_protocol::{
    call,
    whatsapp::{
        Part, Reason, TemplateFound, TemplateOf, TemplateResults as Results, TemplateResultsOf,
        WhatsAppNews,
    },
};
use blank_theme::ActiveTheme;
use blank_ui::{PickChoice, Segmented, SegmentedEvent, icons, sizes::CORNER_CONTROL};
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*, px, svg,
};

use crate::whatsapp::{
    Frame, PlaceView, TemplateKey,
    chats::Files,
    links::one::read_shown_name,
    parts::{
        FormCell, Pictures, amount::count, ask, form_page, form_section, phone_side,
        template_phone, why_words,
    },
};

/// The times that can be looked at, in days, and the first one.
const TIMES: [(u32, &str); 3] = [
    (7, "Last 7 days"),
    (MONTH, "Last 30 days"),
    (90, "Last 90 days"),
];
const MONTH: u32 = 30;

/// The results of one template.
pub struct TemplateResults {
    frame: Frame,
    template: TemplateKey,
    found: Option<TemplateFound>,
    business: String,
    pictures: Pictures,
    /// The choice of the time.
    time: Entity<Segmented>,
    /// What became of its messages in that time.
    results: Option<Results>,
    reading: [Option<Task<()>>; 3],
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
        [self.reading[0], self.reading[1]] = [name, found];
        self.read_results(cx);
    }

    fn read_results(&mut self, cx: &mut Context<Self>) {
        let days = self
            .time
            .read(cx)
            .chosen()
            .and_then(|days| days.parse().ok());
        let days = days.unwrap_or(MONTH);
        let template = self.template_of();
        let asked = TemplateResultsOf { template, days };
        let take = |this: &mut Self, results: Results, cx: &mut Context<Self>| {
            this.results = Some(results);
            cx.notify();
        };
        self.reading[2] = ask::<call::WhatsAppTemplateResults, _>(&self.frame, asked, cx, take);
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
}

impl Render for TemplateResults {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let (Some(found), Some(results)) = (&self.found, &self.results) else {
            return row;
        };
        let template = &found.template;
        let why = form_section(true, cx).child(self.not_delivered(&results.not_delivered, cx));
        let business = self.business.clone();
        let phone = template_phone(
            "results-phone",
            business,
            template,
            Some(&self.pictures),
            cx,
        );
        row.child(form_page().child(why))
            .child(phone_side(phone, cx))
    }
}
