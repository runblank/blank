//! The settings for calls as they stand on the page, with what a choice hides, such as the
//! times of a day that is closed now.

use blank_protocol::whatsapp::CallSettings;
use blank_whatsapp::SetCalls;

/// What is saved at once. Everything else stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    On,
}

impl Part {
    pub const ALL: [Part; 1] = [Part::On];

    /// Whether the part is the same in both.
    pub fn same(self, one: &CallSettings, other: &CallSettings) -> bool {
        match self {
            Part::On => one.on == other.on,
        }
    }

    /// Puts the part of `from` into `into`.
    pub fn put(self, from: &CallSettings, into: &mut CallSettings) {
        match self {
            Part::On => into.on = from.on,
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
        }
        set
    }
}

/// Everything on the page.
#[derive(Clone)]
pub(super) struct Draft {
    pub on: bool,
}

impl Draft {
    pub fn of(settings: &CallSettings) -> Self {
        let mut draft = Self { on: false };
        for part in Part::ALL {
            draft.take(part, settings);
        }
        draft
    }

    /// Takes one part as the number has it, and keeps what that hides.
    pub fn take(&mut self, part: Part, from: &CallSettings) {
        match part {
            Part::On => self.on = from.on,
        }
    }

    /// The settings as the page has them.
    pub fn settings(&self) -> CallSettings {
        CallSettings {
            on: self.on,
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
}
