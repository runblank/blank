//! The settings for calls as they stand on the page, with what a choice hides, such as the
//! times of a day that is closed now.

use blank_protocol::whatsapp::{
    ButtonFor, CallSettings, Greeting, Hours, Recording, SpecialDay, Voicemail,
};
use blank_whatsapp::{
    CALL_LANGUAGES, FileRef, GREETINGS, RecordedAs, SetCalls, SetRecording, SetVoicemail,
    SpecialDay as SetSpecialDay, Times, Weekday, country_name, rules::numbers::minutes,
};

/// What is saved at once. Everything else stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    On,
    Hours,
    SpecialDays,
    Button,
    Voicemail,
    CallBack,
    Record,
}

impl Part {
    pub const ALL: [Part; 7] = [
        Part::On,
        Part::Hours,
        Part::SpecialDays,
        Part::Button,
        Part::Voicemail,
        Part::CallBack,
        Part::Record,
    ];

    /// Whether the part is the same in both.
    pub fn same(self, one: &CallSettings, other: &CallSettings) -> bool {
        match self {
            Part::On => one.on == other.on,
            Part::Hours => one.hours == other.hours,
            Part::SpecialDays => one.special_days == other.special_days,
            Part::Button => one.button_for == other.button_for,
            Part::Voicemail => one.voicemail == other.voicemail,
            Part::CallBack => one.offer_call_back == other.offer_call_back,
            Part::Record => one.record == other.record,
        }
    }

    /// Puts the part of `from` into `into`.
    pub fn put(self, from: &CallSettings, into: &mut CallSettings) {
        match self {
            Part::On => into.on = from.on,
            Part::Hours => into.hours = from.hours.clone(),
            Part::SpecialDays => into.special_days = from.special_days.clone(),
            Part::Button => into.button_for = from.button_for.clone(),
            Part::Voicemail => into.voicemail = from.voicemail.clone(),
            Part::CallBack => into.offer_call_back = from.offer_call_back,
            Part::Record => into.record = from.record.clone(),
        }
    }

    /// What has to be done so that the number has this part of `settings`.
    pub fn set(self, number: &str, settings: &CallSettings) -> SetCalls {
        let mut set = SetCalls {
            number: number.to_string(),
            ..SetCalls::default()
        };
        match self {
            Part::On => set.on = Some(settings.on),
            Part::Hours => {
                let hours = settings.hours.iter().flatten().cloned();
                let days = Weekday::ALL.map(Weekday::key).into_iter();
                set.hours = Some(days.zip(hours).collect());
            }
            Part::SpecialDays => {
                let days = settings.special_days.iter().map(|special| SetSpecialDay {
                    day: special.day.clone(),
                    hours: special.hours.clone(),
                });
                set.special_days = Some(days.collect());
                set.only_these_days = true;
            }
            Part::Button => set.button_for = Some(button_named(&settings.button_for)),
            Part::Voicemail => set.voicemail = Some(voicemail_set(settings.voicemail.as_ref())),
            Part::CallBack => set.offer_call_back = Some(settings.offer_call_back),
            Part::Record => set.record = Some(record_set(settings.record.as_ref())),
        }
        set
    }
}

fn button_named(button: &ButtonFor) -> String {
    match button {
        ButtonFor::Everyone => "everyone".to_string(),
        ButtonFor::Nobody => "nobody".to_string(),
        ButtonFor::Countries(codes) => {
            let names = codes.iter().map(|code| country_name(code).unwrap_or(code));
            names.collect::<Vec<_>>().join(", ")
        }
    }
}

fn voicemail_set(voicemail: Option<&Voicemail>) -> SetVoicemail {
    let Some(voicemail) = voicemail else {
        return SetVoicemail {
            on: Some(false),
            ..SetVoicemail::default()
        };
    };
    let (greeting, language) = match &voicemail.greeting {
        Greeting::Meta { text, language } => (Some(text.clone()), Some(language.clone())),
        Greeting::Recording { file, .. } => (file.path.clone(), None),
    };
    SetVoicemail {
        on: Some(true),
        greeting,
        language,
        after_seconds: Some(voicemail.after_seconds),
    }
}

fn record_set(record: Option<&Recording>) -> SetRecording {
    let Some(record) = record else {
        return SetRecording {
            on: Some(false),
            ..SetRecording::default()
        };
    };
    SetRecording {
        on: Some(true),
        reason: Some(record.reason.clone()),
        language: Some(record.language.clone()),
        keep: Some(recorded_as(record)),
    }
}

/// What is kept of a recorded call.
fn recorded_as(record: &Recording) -> RecordedAs {
    match (record.sound, record.text) {
        (true, true) => RecordedAs::SoundAndText,
        (false, true) => RecordedAs::Text,
        _ => RecordedAs::Sound,
    }
}

/// The times of one day. It keeps them while the day is closed.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Day {
    pub open: bool,
    /// Never empty, and at most two that a person can set.
    pub times: Vec<Times>,
}

impl Day {
    fn of(hours: &Hours, closed: (&str, &str)) -> Self {
        let closed = || vec![(closed.0.to_string(), closed.1.to_string())];
        Self {
            open: !hours.is_empty(),
            times: match hours.is_empty() {
                true => closed(),
                false => hours.clone(),
            },
        }
    }

    fn hours(&self) -> Hours {
        match self.open {
            true => self.times.clone(),
            false => Vec::new(),
        }
    }

    /// Adds a second time, an hour after the first one ends and two hours long where the day
    /// still has the room.
    pub fn add_time(&mut self) {
        let closes = self.times.last().and_then(|(_, to)| minutes(to));
        let from = (closes.unwrap_or(0) + 60).min(22 * 60);
        let to = (from + 120).min(23 * 60);
        self.times.push((clock(from), clock(to)));
    }
}

/// Minutes since midnight as `HH:MM`.
fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// A day that differs from the week.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Special {
    /// As `YYYY-MM-DD`.
    pub day: String,
    pub hours: Day,
}

/// The times of a week nobody has set yet, and of a special day.
const USUAL: (&str, &str) = ("09:00", "18:00");
const SPECIAL: (&str, &str) = ("10:00", "14:00");

/// Who sees the button, as it is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    Everyone,
    Some,
    Nobody,
}

/// Everything on the page.
#[derive(Clone)]
pub(super) struct Draft {
    pub on: bool,
    pub any_time: bool,
    pub week: [Day; 7],
    /// Days that differ have a place on the page: always when there are hours.
    pub has_special_days: bool,
    pub special_days: Vec<Special>,
    pub button: Button,
    /// The codes of the countries.
    pub countries: Vec<String>,
    pub voicemail: bool,
    /// The greeting is a recording of the business, and not one of Meta's.
    pub own_greeting: bool,
    pub greeting: String,
    pub greeting_language: String,
    pub recording: Option<(FileRef, u32)>,
    pub after_seconds: u32,
    pub call_back: bool,
    pub record: Option<RecordedAs>,
    pub reason: String,
    pub record_language: String,
}

impl Draft {
    pub fn of(settings: &CallSettings) -> Self {
        let english = || CALL_LANGUAGES[0].0.to_string();
        let weekday = |place| Day {
            open: place < 5,
            ..Day::of(&Vec::new(), USUAL)
        };
        let mut draft = Self {
            on: false,
            any_time: true,
            week: std::array::from_fn(weekday),
            has_special_days: false,
            special_days: Vec::new(),
            button: Button::Everyone,
            countries: Vec::new(),
            voicemail: false,
            own_greeting: false,
            greeting: GREETINGS[1].1.to_string(),
            greeting_language: english(),
            recording: None,
            after_seconds: 20,
            call_back: false,
            record: None,
            reason: String::new(),
            record_language: english(),
        };
        for part in Part::ALL {
            draft.take(part, settings);
        }
        draft
    }

    /// Takes one part as the number has it, and keeps what that hides.
    pub fn take(&mut self, part: Part, from: &CallSettings) {
        match part {
            Part::On => self.on = from.on,
            Part::Hours => {
                self.any_time = from.hours.is_none();
                for (day, hours) in self.week.iter_mut().zip(from.hours.iter().flatten()) {
                    match hours.is_empty() {
                        true => day.open = false,
                        false => *day = Day::of(hours, USUAL),
                    }
                }
                self.has_special_days = !self.any_time || !from.special_days.is_empty();
            }
            Part::SpecialDays => {
                self.has_special_days = !self.any_time || !from.special_days.is_empty();
                let special = from.special_days.iter().map(|special| Special {
                    day: special.day.clone(),
                    hours: Day::of(&special.hours, SPECIAL),
                });
                self.special_days = special.collect();
            }
            Part::Button => match &from.button_for {
                ButtonFor::Everyone => self.button = Button::Everyone,
                ButtonFor::Nobody => self.button = Button::Nobody,
                ButtonFor::Countries(codes) => {
                    self.button = Button::Some;
                    self.countries = codes.clone();
                }
            },
            Part::Voicemail => {
                self.voicemail = from.voicemail.is_some();
                if let Some(voicemail) = &from.voicemail {
                    self.take_voicemail(voicemail);
                }
            }
            Part::CallBack => self.call_back = from.offer_call_back,
            Part::Record => {
                self.record = from.record.as_ref().map(recorded_as);
                if let Some(record) = &from.record {
                    self.reason = record.reason.clone();
                    self.record_language = record.language.clone();
                }
            }
        }
    }

    fn take_voicemail(&mut self, voicemail: &Voicemail) {
        self.after_seconds = voicemail.after_seconds;
        self.own_greeting = matches!(voicemail.greeting, Greeting::Recording { .. });
        match voicemail.greeting.clone() {
            Greeting::Meta { text, language } => {
                self.greeting = text;
                self.greeting_language = language;
            }
            Greeting::Recording { file, seconds } => self.recording = Some((file, seconds)),
        }
    }

    /// The settings as the page has them.
    pub fn settings(&self) -> CallSettings {
        let special = self.special_days.iter().filter(|_| self.has_special_days);
        let special = special.map(|special| SpecialDay {
            day: special.day.clone(),
            hours: special.hours.hours(),
        });
        CallSettings {
            on: self.on,
            hours: (!self.any_time).then(|| self.week.iter().map(Day::hours).collect()),
            special_days: special.collect(),
            button_for: match self.button {
                Button::Everyone => ButtonFor::Everyone,
                Button::Some if !self.countries.is_empty() => {
                    ButtonFor::Countries(self.countries.clone())
                }
                Button::Some | Button::Nobody => ButtonFor::Nobody,
            },
            voicemail: self.voicemail.then(|| Voicemail {
                greeting: self.greeting(),
                after_seconds: self.after_seconds,
            }),
            offer_call_back: self.call_back,
            record: self.record.map(|keep| Recording {
                sound: keep != RecordedAs::Text,
                text: keep != RecordedAs::Sound,
                reason: self.reason.trim().to_string(),
                language: self.record_language.clone(),
            }),
            ..CallSettings::default()
        }
    }

    fn greeting(&self) -> Greeting {
        match (self.own_greeting, &self.recording) {
            (true, recording) => {
                let (file, seconds) = recording.clone().unwrap_or_default();
                Greeting::Recording { file, seconds }
            }
            (false, _) => Greeting::Meta {
                text: self.greeting.clone(),
                language: self.greeting_language.clone(),
            },
        }
    }

    /// Whether the part can be saved as far as it is filled in. Its mistakes are another thing.
    pub fn is_complete(&self, part: Part) -> bool {
        let waits_for_recording = self.voicemail && self.own_greeting && self.recording.is_none();
        part != Part::Voicemail || !waits_for_recording
    }

    /// Takes what somebody else changed meanwhile: each part that stood here as the number had
    /// it before.
    pub fn follow(&mut self, before: &CallSettings, now: &CallSettings) {
        let mine = self.settings();
        for part in Part::ALL {
            if part.same(&mine, before) && !part.same(&mine, now) {
                self.take(part, now);
            }
        }
    }

    /// Opens a day of the week or closes it. A day that was never open gets the times of the
    /// nearest day that is.
    pub fn turn_day(&mut self, place: usize) {
        let nearest = (0..self.week.len())
            .filter(|other| self.week[*other].open)
            .min_by_key(|other| other.abs_diff(place));
        let times = nearest.map(|other| self.week[other].times[..1].to_vec());
        let Some(day) = self.week.get_mut(place) else {
            return;
        };
        day.open = !day.open;
        let unset = day.times == Day::of(&Vec::new(), USUAL).times;
        if let Some(times) = times.filter(|_| day.open && unset) {
            day.times = times;
        }
    }

    /// Adds a day that differs, closed at first, unless it is there.
    pub fn add_special_day(&mut self, day: String) {
        if self.special_days.iter().any(|special| special.day == day) {
            return;
        }
        let hours = Day::of(&Vec::new(), SPECIAL);
        self.special_days.push(Special { day, hours });
        self.special_days.sort_by(|a, b| a.day.cmp(&b.day));
    }

    /// Ticks a country or takes its tick away.
    pub fn turn_country(&mut self, code: &str) {
        match self.countries.iter().position(|known| known == code) {
            Some(place) => {
                self.countries.remove(place);
            }
            None => self.countries.push(code.to_string()),
        }
        self.countries.sort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_hours(from: &str, to: &str) -> CallSettings {
        let mut week = vec![vec![(from.to_string(), to.to_string())]; 6];
        week.push(Vec::new());
        CallSettings {
            hours: Some(week),
            ..CallSettings::default()
        }
    }

    #[test]
    fn what_a_person_changed_stays_when_somebody_else_changes_it_too() {
        let before = with_hours("09:30", "19:00");
        let mut draft = Draft::of(&before);
        draft.turn_day(0);
        let mut now = with_hours("10:00", "18:00");
        now.offer_call_back = true;
        draft.follow(&before, &now);
        assert!(!draft.week[0].open && draft.week[1].times[0].0 == "09:30");
        assert!(draft.call_back);
    }

    #[test]
    fn a_closed_day_opens_with_the_times_of_the_nearest_open_one() {
        let mut draft = Draft::of(&with_hours("09:30", "19:00"));
        draft.turn_day(6);
        assert_eq!(draft.week[6].times, draft.week[5].times);
        // Its own times come back when it was open before.
        draft.week[6].times[0].0 = "12:00".to_string();
        draft.turn_day(6);
        draft.turn_day(6);
        assert_eq!(draft.week[6].times[0].0, "12:00");
    }

    #[test]
    fn a_second_time_stays_within_the_day() {
        let mut day = Day::of(&vec![("09:30".into(), "19:00".into())], USUAL);
        day.add_time();
        assert_eq!(day.times[1], ("20:00".into(), "22:00".into()));
        let mut late = Day::of(&vec![("09:30".into(), "22:30".into())], USUAL);
        late.add_time();
        assert_eq!(late.times[1], ("22:00".into(), "23:00".into()));
    }
}
