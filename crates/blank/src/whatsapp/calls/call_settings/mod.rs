//! When a number takes calls, and what happens when nobody answers.

mod answers;
mod choices;
mod countries;
mod draft;
mod saving;
mod week;

use std::collections::HashMap;

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound, Part as NewsPart, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{PickList, TextStyles, icons};
use blank_whatsapp::{FileRef, Refusal, refusals::chats::no_calls_yet};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, Place, PlaceView,
    call::stopped::stopped,
    parts::{
        DayChosen, DayMenu, FormFieldEvent, FormText, Help, Notice, Switch, Switched, When, ask,
        day_written,
    },
    settings::setting_row,
    write::upload::Uploads,
};

use choices::Pick;
use countries::{CountryMenu, CountryTurned};
use draft::{Draft, Part};

/// How high the fields are, and how wide a choice at the right of a row is.
const FIELD: f32 = 28.0;
const CHOICE: f32 = 186.0;

/// How many people a number can write to in a day before Meta turns on its calls.
const TRUSTED_FROM: u32 = 2_000;

/// The call settings of one number.
pub struct CallSettings {
    frame: Frame,
    number: String,
    /// The number as the server has it. Missing until it was read.
    found: Option<NumberFound>,
    /// What stands on the page. Everything in it is saved by itself.
    draft: Option<Draft>,
    /// What was refused, each with the part it was about, until that part is changed.
    refused: Vec<(Part, Refusal)>,
    saving: bool,
    /// The number was changed while something was saved, so it is read again after that.
    behind: bool,
    reading: Option<Task<()>>,
    on: Entity<Switch>,
    call_back: Entity<Switch>,
    /// The fields with choices, each made when it is first drawn.
    picks: HashMap<Pick, (Entity<PickList>, Subscription)>,
    calendar: Entity<DayMenu>,
    countries: Entity<CountryMenu>,
    reason: Option<(Entity<FormText>, Subscription)>,
    uploads: Entity<Uploads>,
    /// A greeting that is on its way to the workspace.
    arriving: Option<FileRef>,
    _heard: Vec<Subscription>,
}

impl CallSettings {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let on = cx.new(|cx| Switch::new(false, cx));
        let call_back = cx.new(|cx| Switch::new(false, cx));
        let calendar = cx.new(|cx| DayMenu::new(FIELD, cx));
        let countries = cx.new(|_| CountryMenu::new());
        let uploads = cx.new(|_| Uploads::new(frame.store().cloned()));
        let mut heard = vec![
            cx.subscribe(&on, |this, switch, _: &Switched, cx| {
                let on = switch.read(cx).is_on();
                this.change(Part::On, cx, |draft| draft.on = on);
            }),
            cx.subscribe(&call_back, |this, switch, _: &Switched, cx| {
                let on = switch.read(cx).is_on();
                this.change(Part::CallBack, cx, |draft| draft.call_back = on);
            }),
            cx.subscribe(&calendar, |this, _, DayChosen(day), cx| {
                let day = day_written(*day);
                this.change(Part::SpecialDays, cx, |draft| draft.add_special_day(day));
            }),
            cx.subscribe(&countries, |this, _, CountryTurned(code), cx| {
                this.change(Part::Button, cx, |draft| draft.turn_country(code));
            }),
            cx.subscribe(&uploads, |this, _, event, cx| this.greeting_came(event, cx)),
            cx.on_release(Self::left),
        ];
        // What Meta has stopped stands in the store.
        let store = frame.store();
        heard.extend(store.map(|store| cx.observe(store, |_, _, cx| cx.notify())));
        let mut this = Self {
            frame,
            number,
            found: None,
            draft: None,
            refused: Vec::new(),
            saving: false,
            behind: false,
            reading: None,
            on,
            call_back,
            picks: HashMap::new(),
            calendar,
            countries,
            reason: None,
            uploads,
            arriving: None,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = ByName {
            name: self.number.clone(),
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppNumber, _>(&frame, asked, cx, |this, found, cx| {
            if let Some(found) = found {
                this.came(found, cx);
            }
        });
    }

    /// Takes the number as it is now. What a person has changed here meanwhile stays.
    fn came(&mut self, found: NumberFound, cx: &mut Context<Self>) {
        match (&mut self.draft, &self.found) {
            (Some(draft), Some(before)) => draft.follow(&before.calls, &found.calls),
            _ => self.draft = Some(Draft::of(&found.calls)),
        }
        self.found = Some(found);
        cx.notify();
    }

    /// The field for why calls are recorded.
    fn reason(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<FormText> {
        if let Some((field, _)) = &self.reason {
            return field.clone();
        }
        let most = blank_whatsapp::rules::numbers::LONGEST_RECORDING_REASON;
        let field = cx.new(|cx| {
            FormText::with_input(window, cx, |input| input.with_max_length(most)).high(FIELD)
        });
        let heard = cx.subscribe(&field, |this, field, event, cx| match event {
            FormFieldEvent::Changed => {
                let text = field.read(cx).text(cx).to_string();
                if let Some(draft) = &mut this.draft {
                    draft.reason = text;
                }
                cx.notify();
            }
            FormFieldEvent::Paused | FormFieldEvent::Left => this.change(Part::Record, cx, |_| ()),
            FormFieldEvent::VariableWanted | FormFieldEvent::Removed => {}
        });
        self.reason = Some((field.clone(), heard));
        field
    }
}

impl PlaceView for CallSettings {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if !news.parts.contains(&NewsPart::Number) {
            return;
        }
        match self.saving {
            true => self.behind = true,
            false => self.read(cx),
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let calendar = self.calendar.read(cx).is_open();
        self.calendar.update(cx, |calendar, cx| calendar.close(cx));
        self.countries.update(cx, |menu, cx| menu.close(cx)) || calendar
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.saving.then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        Some(self.refused.first()?.1.why.clone().into())
    }
}

impl CallSettings {
    /// How many people the number can write to in a day, when Meta allows it no calls for that.
    fn limit(&self) -> Option<u32> {
        let limit = self.found.as_ref()?.number.people_a_day?;
        (limit < TRUSTED_FROM).then_some(limit)
    }

    /// What stands over the settings: where else the calls ring, and what Meta has done.
    fn notices(&self, cx: &App) -> Vec<Notice> {
        let Some(found) = &self.found else {
            return Vec::new();
        };
        let standing = self.frame.store().and_then(|s| s.read(cx).whatsapp());
        let stopped = standing.and_then(|standing| stopped(standing, &self.number));
        let forced = found.calls.voicemail_forced_at;
        let meta = if let Some(limit) = self.limit() {
            let words = no_calls_yet(limit.into()).why;
            Some(Notice::new(words).button(Help::Verify.button(&self.frame)))
        } else if let Some(stopped) = stopped {
            Some(Notice::new(stopped).button(Help::Review.button(&self.frame)))
        } else {
            forced.map(|at| {
                let day = When::at(at).full_date();
                Notice::new(format!(
                    "Meta turned on voicemail for this number on {day} because too many calls \
                     went unanswered."
                ))
            })
        };
        let elsewhere = found.calls.phone_system.as_ref().map(|_| {
            let words = blank_whatsapp::refusals::chats::calls_in_the_phone_system(&self.number);
            Notice::new(words.why).calm().icon(icons::PHONE)
        });
        elsewhere.into_iter().chain(meta).collect()
    }

    /// The company's own phone system, which has a page of its own.
    fn phone_system(&self, cx: &App) -> Div {
        let found = self.found.as_ref();
        let system = found.and_then(|found| found.calls.phone_system.as_ref());
        let (under, button) = match system {
            Some(system) => (format!("{}, port {}", system.server, system.port), "Edit"),
            None => ("Not connected".to_string(), "Connect"),
        };
        let place = Place::PhoneSystem {
            number: self.number.clone(),
        };
        let button = self.frame.opens("phone-system", button, place).plain();
        explained("Phone system", Some(under.into()), button, cx)
    }

    /// What was refused of a part, under the row it is about.
    fn refusal(&self, part: Part, cx: &App) -> Option<Div> {
        let mut refused = self.refused.iter();
        let (_, refused) = refused.find(|(about, _)| *about == part)?;
        Some(mistake(refused.why.clone(), cx).mb(px(11.0)))
    }
}

/// One setting: its name and, at the right, how it is set.
fn row(name: &'static str, set: impl IntoElement, cx: &App) -> Div {
    explained(name, None, set, cx)
}

/// The same with a quiet line under the name.
fn explained(
    name: &'static str,
    under: Option<SharedString>,
    set: impl IntoElement,
    cx: &App,
) -> Div {
    let soft = cx.theme().colors.soft;
    let name = div().text_strong().line_height(px(20.0)).child(name);
    let under = under.map(|under| div().truncate().text_color(soft).child(under));
    setting_row(11.0, cx)
        .child(div().flex_1().min_w_0().child(name).children(under))
        .child(set)
}

/// What is wrong, in red.
fn mistake(why: impl Into<SharedString>, cx: &App) -> Div {
    let line = div().text_meta().text_color(cx.theme().colors.bad);
    line.child(why.into())
}

impl Render for CallSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        let Some(draft) = self.draft.clone() else {
            return page;
        };
        let on = draft.on;
        // What is on can still be turned off.
        let off = !on && self.limit().is_some();
        self.on.update(cx, |switch, cx| switch.show(on, off, cx));
        let back = draft.call_back;
        self.call_back
            .update(cx, |switch, cx| switch.show(back, false, cx));
        let notices = self.notices(cx).into_iter().enumerate();
        let notices = notices.map(|(place, notice)| {
            let first = div().when(place > 0, |this| this.mt(px(8.0)));
            first.mb(px(4.0)).child(notice)
        });
        let mut rows: Vec<AnyElement> = Vec::new();
        if on {
            rows.extend(self.week(&draft, window, cx));
            rows.extend(self.special_days(&draft, window, cx));
            rows.extend(self.button(&draft, window, cx));
            rows.extend(self.voicemail(&draft, window, cx));
            let back = "Ask callers if you can call them back";
            rows.push(row(back, self.call_back.clone(), cx).into_any_element());
            rows.extend(self.refusal(Part::CallBack, cx).map(Div::into_any_element));
            rows.extend(self.record(&draft, window, cx));
            rows.push(self.phone_system(cx).into_any_element());
        }
        page.children(notices)
            .child(row("Take calls in Blank", self.on.clone(), cx))
            .children(self.refusal(Part::On, cx))
            .children(rows)
    }
}
