//! Asking Meta for the blue tick.

use blank_protocol::{
    call,
    whatsapp::{
        BlueTick as Stands, BlueTickAnswer, ByName, NumberFound, Part, Problem, WhatsAppNews,
    },
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use blank_whatsapp::{AskBlueTick, Refusal};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px, svg,
};

use super::{refused_words, seen::seen};
use crate::{
    cloud_file::now_secs,
    whatsapp::{
        Frame, PlaceView,
        chats::Files,
        frame::first_why,
        parts::{FormCell, Help, Notice, NoticeSign, When, ask, form_page, form_section},
        write::send::run,
    },
};

/// How long a number has to be on WhatsApp's platform before Meta can be asked.
const WAITS: i64 = 30 * 24 * 60 * 60;

/// The blue tick of one number.
pub struct BlueTick {
    frame: Frame,
    number: String,
    /// How the number stands, once the server has said.
    found: Option<NumberFound>,
    /// Why Meta could not be asked.
    refused: Vec<Refusal>,
    asking: Option<Task<()>>,
    reading: Option<Task<()>>,
    /// Where the photo of the business comes from.
    files: Entity<Files>,
    _heard: Subscription,
}

impl BlueTick {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let heard = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            number,
            found: None,
            refused: Vec::new(),
            asking: None,
            reading: None,
            files,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let name = self.number.clone();
        let take = |this: &mut Self, found, cx: &mut Context<Self>| {
            this.found = found;
            cx.notify();
        };
        let asked = ask::<call::WhatsAppNumber, _>(&self.frame, ByName { name }, cx, take);
        self.reading = asked;
    }

    fn ask_meta(&mut self, cx: &mut Context<Self>) {
        let number = self.number.clone();
        let Some(store) = self.frame.store().filter(|_| self.asking.is_none()) else {
            return;
        };
        let asked = run::<AskBlueTick>(store, &AskBlueTick { number }, cx);
        self.refused.clear();
        self.asking = Some(cx.spawn(async move |this, cx| {
            let refused = asked.await;
            this.update(cx, |this, cx| {
                this.asking = None;
                this.refused = refused;
                this.read(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// What Meta said so far.
    fn answer(&self, answer: BlueTickAnswer) -> Option<Notice> {
        let day = |at| When::at(at).full_date();
        Some(match answer {
            BlueTickAnswer::NotAsked => return None,
            BlueTickAnswer::Waiting { asked_at } => {
                let asked = day(asked_at);
                let words = format!("You asked on {asked}. Meta hasn't answered yet.");
                Notice::new(words).sign(NoticeSign::Clock)
            }
            BlueTickAnswer::Yes { at } => {
                let words = format!("Meta gave {} the blue tick on {}.", self.number, day(at));
                Notice::new(words).icon(icons::CHECK).calm()
            }
            BlueTickAnswer::No { at, again_at } => {
                let (at, again) = (day(at), day(again_at));
                Notice::new(format!(
                    "Meta said no on {at}. You can ask again on {again}."
                ))
            }
        })
    }

    /// What Meta asks for, each with whether it is so.
    fn asks_for(&self, found: &NumberFound, cx: &App) -> [Div; 4] {
        let tick = &found.blue_tick;
        let since = When::at(tick.since).full_date();
        let on_platform = format!("On WhatsApp's business platform since {since}");
        let on_platform = if is_early(tick) {
            let from = When::at(tick.since + WAITS).full_date();
            let words =
                format!("{on_platform}. Meta wants 30 days first, so you can ask on {from}.");
            line(Mark::Waits, words, cx)
        } else {
            line(Mark::Good, on_platform, cx)
        };
        let verified = match tick.verified_at {
            Some(at) => {
                let day = When::at(at).full_date();
                line(Mark::Good, format!("Business verified on {day}"), cx)
            }
            None => line(Mark::Missing, "Business not verified yet", cx)
                .child(Help::Verify.button(&self.frame).plain()),
        };
        let name = match tick.name_approved {
            true => {
                let words = format!("Name approved: {}", found.profile.name);
                line(Mark::Good, words, cx)
            }
            false => {
                let words = format!("Meta is still checking the name of {}.", self.number);
                line(Mark::Waits, words, cx)
            }
        };
        let rules = match self.has_low_quality(cx) {
            false => line(Mark::Good, "Messages follow Meta's rules", cx),
            true => {
                let words = format!(
                    "{} has low quality because people blocked or reported its messages.",
                    self.number
                );
                line(Mark::Missing, words, cx)
            }
        };
        [on_platform, verified, name, rules]
    }

    fn has_low_quality(&self, cx: &App) -> bool {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        let is_mine = |problem: &Problem| matches!(problem, Problem::LowQuality { number } if *number == self.number);
        standing.is_some_and(|standing| standing.problems.iter().any(is_mine))
    }
}

/// Whether the number is too new on WhatsApp's platform to be asked for.
fn is_early(tick: &Stands) -> bool {
    tick.since + WAITS > now_secs() as i64
}

/// Whether the button is there, and whether Meta can be asked with it now.
fn button(tick: &Stands) -> Option<bool> {
    match tick.answer {
        _ if tick.verified_at.is_none() => None,
        BlueTickAnswer::NotAsked => Some(!is_early(tick)),
        BlueTickAnswer::No { again_at, .. } => (again_at <= now_secs() as i64).then_some(true),
        BlueTickAnswer::Waiting { .. } | BlueTickAnswer::Yes { .. } => None,
    }
}

/// What stands before a line of the list.
#[derive(Clone, Copy)]
enum Mark {
    Good,
    Waits,
    Missing,
}

/// One thing Meta asks for or a business gets.
fn line(mark: Mark, words: impl Into<SharedString>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let (icon, ink) = match mark {
        Mark::Good => (icons::CHECK, colors.status_ok),
        Mark::Waits => (icons::CLOCK, colors.note_ink),
        Mark::Missing => (icons::CIRCLE_ALERT, colors.bad),
    };
    let sign = svg().data(icon).flex_none().size(px(15.0)).text_color(ink);
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_h(px(20.0))
        .text_body()
        .line_height(px(19.0))
        .text_color(colors.ink)
        .child(sign)
        .child(div().flex_1().min_w_0().child(words.into()))
}

/// A list of such lines under its name.
fn list(name: &'static str, lines: impl IntoIterator<Item = Div>) -> FormCell {
    let lines = div().flex().flex_col().gap(px(9.0)).children(lines);
    FormCell::new(name).columns(4).child(lines)
}

impl PlaceView for BlueTick {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let can_ask = (self.found.as_ref()).and_then(|found| button(&found.blue_tick));
        let ask = can_ask.map(|can_ask| {
            Button::new("ask-meta", "Ask Meta")
                .working(self.asking.is_some())
                .disabled(!can_ask)
                .on_click(cx.listener(|this, _, _, cx| this.ask_meta(cx)))
                .into_any_element()
        });
        let refused = self.refused.first().map(|one| refused_words(one, cx));
        refused.into_iter().chain(ask).collect()
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) || news.parts.contains(&Part::Standing) {
            self.read(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.asking.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }
}

impl Render for BlueTick {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_1().min_h_0();
        let Some(found) = &self.found else {
            return page;
        };
        let answer = self.answer(found.blue_tick.answer);
        let gets = [
            "A blue tick beside your name",
            "People find you when they search in WhatsApp",
            "You can make groups",
        ];
        let gets = gets.map(|words| line(Mark::Good, words, cx));
        let section = form_section(true, cx)
            .children(answer.map(|answer| div().col_span(4).child(answer)))
            .child(list("What Meta asks for", self.asks_for(found, cx)))
            .child(list("What you get", gets));
        let username = found.username.now.as_deref();
        page.child(form_page().child(section))
            .child(seen(found, true, username, &self.files, cx))
    }
}
