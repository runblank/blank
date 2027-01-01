//! The settings for calls as they stand on the page, with what a choice hides, such as the
//! times of a day that is closed now.

use blank_protocol::whatsapp::{ButtonFor, CallSettings};
use blank_whatsapp::{SetCalls, country_name};

/// What is saved at once. Everything else stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    On,
    Button,
    CallBack,
}

impl Part {
    pub const ALL: [Part; 3] = [Part::On, Part::Button, Part::CallBack];

    /// Whether the part is the same in both.
    pub fn same(self, one: &CallSettings, other: &CallSettings) -> bool {
        match self {
            Part::On => one.on == other.on,
            Part::Button => one.button_for == other.button_for,
            Part::CallBack => one.offer_call_back == other.offer_call_back,
        }
    }

    /// Puts the part of `from` into `into`.
    pub fn put(self, from: &CallSettings, into: &mut CallSettings) {
        match self {
            Part::On => into.on = from.on,
            Part::Button => into.button_for = from.button_for.clone(),
            Part::CallBack => into.offer_call_back = from.offer_call_back,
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
            Part::CallBack => set.offer_call_back = Some(settings.offer_call_back),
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
    pub call_back: bool,
}

impl Draft {
    pub fn of(settings: &CallSettings) -> Self {
        let mut draft = Self {
            on: false,
            button: Button::Everyone,
            countries: Vec::new(),
            call_back: false,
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
            Part::CallBack => self.call_back = from.offer_call_back,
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
            offer_call_back: self.call_back,
            ..CallSettings::default()
        }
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
