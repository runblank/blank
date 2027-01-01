//! The settings for calls as they stand on the page, with what a choice hides, such as the
//! times of a day that is closed now.

use blank_protocol::whatsapp::{ButtonFor, CallSettings, Greeting, Recording, Voicemail};
use blank_whatsapp::{
    CALL_LANGUAGES, FileRef, GREETINGS, RecordedAs, SetCalls, SetRecording, SetVoicemail,
    country_name,
};

/// What is saved at once. Everything else stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    On,
    Button,
    Voicemail,
    CallBack,
    Record,
}

impl Part {
    pub const ALL: [Part; 5] = [
        Part::On,
        Part::Button,
        Part::Voicemail,
        Part::CallBack,
        Part::Record,
    ];

    /// Whether the part is the same in both.
    pub fn same(self, one: &CallSettings, other: &CallSettings) -> bool {
        match self {
            Part::On => one.on == other.on,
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
        let mut draft = Self {
            on: false,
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
        CallSettings {
            on: self.on,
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
