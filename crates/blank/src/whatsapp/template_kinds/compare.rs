//! Comparing two templates.

use blank_core::Filter;
use blank_protocol::{
    call,
    whatsapp::{Part, TemplateOf, TemplateResults, TemplateResultsOf, WhatsAppNews},
};
use blank_ui::{PickChoice, Segmented, SegmentedEvent};
use blank_whatsapp::{CompareTemplates as Compare, Refusal, Template, TemplateFigures, stops};
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::{pick::PickTemplate, shown::ShownTemplate};
use crate::whatsapp::{
    Frame, PlaceView, TemplateKey,
    links::one::read_shown_name,
    parts::{ChooseFor, Notice, ask},
    write::send::did_not_work,
};

/// Over how many days the results can be counted. It begins with the last.
const PERIODS: [(u32, &str); 4] = [
    (7, "7 days"),
    (30, "30 days"),
    (60, "60 days"),
    (90, "90 days"),
];

/// One of the two templates.
pub(super) struct Side {
    pub template: Option<TemplateKey>,
    pub shown: ShownTemplate,
    /// How often it was sent in the days that are chosen.
    pub sent: Option<u64>,
    counting: Option<Task<()>>,
}

/// Two templates side by side.
pub struct CompareTemplates {
    frame: Frame,
    pub(super) sides: [Side; 2],
    days: u32,
    period: Entity<Segmented>,
    /// What Meta says about the two, once it has answered.
    pub(super) figures: Option<[TemplateFigures; 2]>,
    refused: Vec<Refusal>,
    /// The name customers see above a chat.
    pub(super) business: SharedString,
    comparing: Option<Task<()>>,
    _naming: Option<Task<()>>,
    _heard: Subscription,
}

impl CompareTemplates {
    pub fn new(
        first: Option<TemplateKey>,
        second: Option<TemplateKey>,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        let (days, chosen) = PERIODS[PERIODS.len() - 1];
        let period = cx.new(|cx| {
            let choices = PERIODS.map(|(_, name)| PickChoice::new(name, name));
            let period = Segmented::new(cx)
                .like_field()
                .with_choices(choices.to_vec());
            period.with_chosen(chosen)
        });
        let heard = cx.subscribe(&period, |this, _, SegmentedEvent::Picked(key), cx| {
            let mut all = PERIODS.iter();
            if let Some((days, _)) = all.find(|(_, name)| *name == key.as_ref()) {
                this.days = *days;
                this.count(cx);
            }
        });
        let naming = read_shown_name(&frame, None, cx, |this: &mut Self, name, cx| {
            this.business = name.into();
            cx.notify();
        });
        let side = |cx: &mut Context<Self>| Side {
            template: None,
            shown: ShownTemplate::new(&frame, cx),
            sent: None,
            counting: None,
        };
        let mut this = Self {
            sides: [side(cx), side(cx)],
            frame,
            days,
            period,
            figures: None,
            refused: Vec::new(),
            business: SharedString::default(),
            comparing: None,
            _naming: naming,
            _heard: heard,
        };
        for (at, template) in [first, second].into_iter().enumerate() {
            this.show(at, template, cx);
        }
        this.count(cx);
        this
    }

    fn show(&mut self, at: usize, template: Option<TemplateKey>, cx: &mut Context<Self>) {
        let side = &mut self.sides[at];
        side.template.clone_from(&template);
        side.sent = None;
        let mine: fn(&mut Self) -> &mut ShownTemplate = match at {
            0 => |this| &mut this.sides[0].shown,
            _ => |this| &mut this.sides[1].shown,
        };
        side.shown.show(&self.frame, template, mine, cx);
    }

    /// Counts again how often each was sent, and has Meta compare the two.
    fn count(&mut self, cx: &mut Context<Self>) {
        for at in 0..self.sides.len() {
            let Some(key) = &self.sides[at].template else {
                continue;
            };
            let of = TemplateResultsOf {
                template: TemplateOf {
                    name: key.name.clone(),
                    language: key.language.clone(),
                },
                days: self.days,
            };
            let came = move |this: &mut Self, results: TemplateResults, cx: &mut Context<Self>| {
                let days = results.days.iter();
                this.sides[at].sent = Some(days.map(|day| day.sent).sum());
                cx.notify();
            };
            let counting = ask::<call::WhatsAppTemplateResults, _>(&self.frame, of, cx, came);
            self.sides[at].counting = counting;
        }
        self.compare(cx);
    }

    fn compare(&mut self, cx: &mut Context<Self>) {
        self.figures = None;
        self.refused.clear();
        self.comparing = None;
        cx.notify();
        let [Some(first), Some(second)] = self.sides.each_ref().map(|side| side.template.as_ref())
        else {
            return;
        };
        let with = Compare {
            first: first.name.clone(),
            second: second.name.clone(),
            days: self.days,
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) = store.and_then(|store| store.whatsapp_do::<Compare>(&with, cx)) else {
            return;
        };
        self.comparing = Some(cx.spawn(async move |this, cx| {
            let done = asked.await.ok();
            this.update(cx, |this, cx| {
                match done {
                    Some(done) if done.gave.is_some() => {
                        let gave = done.gave.map(|gave| [gave.first, gave.second]);
                        this.figures = gave;
                    }
                    Some(done) if stops(&done.refused) => this.refused = done.refused,
                    _ => this.refused = vec![did_not_work()],
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Lets the person choose another template for this side. The one on the other is left out.
    pub(super) fn choose(&self, at: usize, cx: &mut Context<Self>) {
        let other = self.sides[1 - at].template.as_ref();
        let others = other.map(|other| Filter {
            column: "other_than".to_string(),
            keep: vec![other.name.clone()],
            from: None,
            to: None,
        });
        let why = ChooseFor {
            business: self.business.clone(),
            pictures: Some(self.sides[at].shown.pictures.clone()),
            only: others.into_iter().collect(),
            ..ChooseFor::default()
        };
        let this = cx.weak_entity();
        let take = move |template: Template, cx: &mut App| {
            let key = TemplateKey {
                name: template.name,
                language: template.language,
            };
            this.update(cx, |this, cx| {
                this.show(at, Some(key), cx);
                this.count(cx);
            })
            .ok();
        };
        PickTemplate::open(why, &self.frame, take, cx);
    }
}

impl PlaceView for CompareTemplates {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![self.period.clone().into_any_element()]
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates) {
            self.count(cx);
        }
    }
}

impl Render for CompareTemplates {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notices = self.refused.iter().map(|refused| {
            let notice = Notice::new(refused.why.clone());
            div().mt(px(14.0)).mx(px(26.0)).child(notice)
        });
        let notices: Vec<_> = notices.collect();
        let sides = [0, 1].map(|at| self.side(at, cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(notices)
            .child(div().flex().flex_1().min_h_0().children(sides))
    }
}
