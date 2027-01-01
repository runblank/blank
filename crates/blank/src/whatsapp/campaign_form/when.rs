//! When a campaign goes out: now, or on a day and at a time.

use blank_ui::{PickChoice, Segmented, SegmentedEvent, icons};
use blank_whatsapp::{Clock, Refusal, rules::campaigns::in_the_past};
use gpui::{Context, Div, Entity, Subscription, Window, prelude::*};

use super::{CampaignForm, values::moment};
use crate::{
    cloud_file::now_secs,
    cloud_time::{LocalDay, day_number},
    whatsapp::parts::{
        FormCell, When, form_section,
        moment_fields::{MomentFields, MomentPart},
        month::days_after,
        short_date,
    },
};

const NOW: &str = "Send now";
const LATER: &str = "Schedule";

/// The times a campaign can be scheduled for.
const TIMES: [&str; 6] = ["09:00", "10:00", "11:00", "12:00", "16:00", "18:00"];

/// When a campaign goes out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoesOut {
    /// On the day and at the time, and not right away.
    pub later: bool,
    pub day: LocalDay,
    /// Written like `11:00`.
    pub time: String,
}

impl Default for GoesOut {
    fn default() -> Self {
        Self {
            later: false,
            day: days_after(When::now().day(), 2),
            time: TIMES[2].to_string(),
        }
    }
}

impl GoesOut {
    /// It is scheduled for the moment `at`, in seconds since 1970.
    pub fn on(at: i64) -> Self {
        // The stamp is written like `2027-01-02T10:00:00+05:30`.
        let written = Clock::of(None).stamp(at);
        Self {
            later: true,
            day: When::at(at).day(),
            time: written.get(11..16).unwrap_or(TIMES[2]).to_string(),
        }
    }

    /// A draft is meant for the moment `at`. When that has passed, it still goes out later.
    pub fn meant_for(at: i64) -> Self {
        if at > now_secs() as i64 {
            return Self::on(at);
        }
        Self {
            later: true,
            ..Self::default()
        }
    }

    /// As the function that starts a campaign takes it. `None` means now.
    pub fn written(&self) -> Option<String> {
        self.later.then(|| moment(self.day, &self.time))
    }

    /// The same in seconds since 1970.
    pub fn at(&self) -> i64 {
        let later = self.written();
        let later = later.and_then(|later| Clock::of(None).read(&later));
        later.unwrap_or_else(|| now_secs() as i64)
    }

    /// Goes out on `day`, or today when that day has passed.
    pub fn choose_day(&mut self, day: LocalDay) {
        self.day = from_today(day);
    }

    /// The day in words, for the button: `Jan 2, 2027`.
    pub fn day_in_words(&self) -> String {
        short_date(self.day)
    }

    /// What is wrong with the time.
    pub fn wrong(&self) -> Option<Refusal> {
        (self.later && self.at() <= now_secs() as i64).then(in_the_past)
    }
}

/// The day itself, or today when it has passed.
pub fn from_today(day: LocalDay) -> LocalDay {
    let today = When::now().day();
    let passed = day_number(day) < day_number(today);
    if passed { today } else { day }
}

/// The fields of the section "When".
pub struct WhenFields {
    choice: Entity<Segmented>,
    pub moment: MomentFields,
    _heard: Subscription,
}

impl WhenFields {
    pub fn new(window: &mut Window, cx: &mut Context<CampaignForm>) -> Self {
        let choices = [NOW, LATER].map(|words| PickChoice::new(words, words));
        let choice = cx.new(|cx| {
            let choice = Segmented::new(cx).like_field().tall().full();
            choice.with_choices(choices.to_vec()).with_chosen(NOW)
        });
        let heard = cx.subscribe(&choice, |this, _, event, cx| {
            let SegmentedEvent::Picked(key) = event;
            this.goes_out.later = key == LATER;
            this.keep_time(cx);
        });
        let chosen = |this: &mut CampaignForm, part, cx: &mut Context<CampaignForm>| {
            match part {
                MomentPart::Day(day) => this.goes_out.choose_day(day),
                MomentPart::Time(time) => this.goes_out.time = time,
            }
            this.keep_time(cx);
        };
        Self {
            choice,
            moment: MomentFields::new(&TIMES, "", chosen, window, cx),
            _heard: heard,
        }
    }
}

impl CampaignForm {
    /// The draft is meant for the time that was just chosen.
    fn keep_time(&mut self, cx: &mut Context<Self>) {
        self.written.at = self.goes_out.written();
        self.keep_soon(cx);
        cx.notify();
    }

    pub(super) fn when(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let goes_out = self.goes_out.clone();
        let fields = self.when.get_or_insert_with(|| WhenFields::new(window, cx));
        let chosen = if goes_out.later { LATER } else { NOW };
        fields.choice.update(cx, |choice, cx| {
            if choice.chosen() != Some(chosen) {
                choice.set_chosen(Some(chosen.into()), cx);
            }
        });
        let section =
            form_section(false, cx).child(FormCell::new("When").child(fields.choice.clone()));
        if !goes_out.later {
            return section;
        }
        let wrong = goes_out.wrong();
        let words = (goes_out.day_in_words(), icons::CALENDAR);
        let day = fields.moment.day(
            "goes-out-on",
            words,
            wrong.is_some(),
            Some(goes_out.day),
            cx,
        );
        let time = fields.moment.time(Some(&goes_out.time), cx);
        section
            .child(FormCell::new("Date").columns(1).mistakes(&wrong).child(day))
            .child(FormCell::new("Time").columns(1).child(time))
    }
}
