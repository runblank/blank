//! The fields with choices on the page: what each offers, and what a choice changes.

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::{
    CALL_LANGUAGES, GREETINGS, RecordedAs, country_of_phone, rules::numbers::RINGS_FOR,
};
use gpui::{Context, Div, Window, div, prelude::*, px};

use super::{
    CallSettings,
    draft::{Button, Draft, Part},
};

/// One of the fields.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Pick {
    Hours,
    Button,
    Voicemail,
    Greeting,
    GreetingLanguage,
    StartsAfter,
    Record,
    RecordLanguage,
}

const HOURS: [&str; 2] = ["Any time", "Set hours"];
const BUTTON: [(&str, Button); 3] = [
    ("Everyone", Button::Everyone),
    ("Some countries", Button::Some),
    ("Nobody", Button::Nobody),
];
const VOICEMAIL: [&str; 2] = ["Ask for a voicemail", "Do nothing"];
const OWN_GREETING: &str = "My own recording";
const RECORD: [(&str, Option<RecordedAs>); 4] = [
    ("Off", None),
    ("Sound", Some(RecordedAs::Sound)),
    ("Text", Some(RecordedAs::Text)),
    ("Sound and text", Some(RecordedAs::SoundAndText)),
];

/// The name of `value` among `all`.
fn named<T: PartialEq>(all: &[(&'static str, T)], value: &T) -> String {
    let mut known = all.iter().filter(|(_, known)| known == value);
    known.next().map_or("", |(name, _)| name).to_string()
}

fn plain<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<PickChoice> {
    let names = names.into_iter().map(str::to_string);
    names
        .map(|name| PickChoice::new(name.clone(), name))
        .collect()
}

impl Pick {
    /// What the field offers, and which of it is chosen.
    fn offers(&self, draft: &Draft) -> (Vec<PickChoice>, String) {
        let languages = || plain(CALL_LANGUAGES.map(|(name, _)| name));
        match self {
            Pick::Hours => {
                let chosen = HOURS[usize::from(!draft.any_time)];
                (plain(HOURS), chosen.to_string())
            }
            Pick::Button => {
                let names = BUTTON.map(|(name, _)| name);
                (plain(names), named(&BUTTON, &draft.button))
            }
            Pick::Voicemail => {
                let chosen = VOICEMAIL[usize::from(!draft.voicemail)];
                (plain(VOICEMAIL), chosen.to_string())
            }
            Pick::Greeting => {
                let own = [OWN_GREETING];
                let greetings = GREETINGS.iter().map(|(_, words)| *words).chain(own);
                let chosen = match draft.own_greeting {
                    true => OWN_GREETING,
                    false => &draft.greeting,
                };
                (plain(greetings), chosen.to_string())
            }
            Pick::GreetingLanguage => (languages(), draft.greeting_language.clone()),
            Pick::StartsAfter => {
                let after = |seconds: &u32| {
                    PickChoice::new(seconds.to_string(), format!("{seconds} seconds"))
                };
                let chosen = draft.after_seconds.to_string();
                (RINGS_FOR.iter().map(after).collect(), chosen)
            }
            Pick::Record => {
                let names = RECORD.map(|(name, _)| name);
                (plain(names), named(&RECORD, &draft.record))
            }
            Pick::RecordLanguage => (languages(), draft.record_language.clone()),
        }
    }

    /// The part of the settings it belongs to.
    fn part(&self) -> Part {
        match self {
            Pick::Hours => Part::Hours,
            Pick::Button => Part::Button,
            Pick::Voicemail | Pick::Greeting | Pick::GreetingLanguage | Pick::StartsAfter => {
                Part::Voicemail
            }
            Pick::Record | Pick::RecordLanguage => Part::Record,
        }
    }

    /// Puts what was chosen into `draft`.
    fn choose(&self, chosen: &str, draft: &mut Draft) {
        match self {
            Pick::Hours => {
                draft.any_time = chosen == HOURS[0];
            }
            Pick::Button => {
                let mut known = BUTTON.iter().filter(|(name, _)| *name == chosen);
                if let Some((_, button)) = known.next() {
                    draft.button = *button;
                }
            }
            Pick::Voicemail => draft.voicemail = chosen == VOICEMAIL[0],
            Pick::Greeting => {
                draft.own_greeting = chosen == OWN_GREETING;
                if !draft.own_greeting {
                    draft.greeting = chosen.to_string();
                }
            }
            Pick::GreetingLanguage => draft.greeting_language = chosen.to_string(),
            Pick::StartsAfter => {
                draft.after_seconds = chosen.parse().unwrap_or(draft.after_seconds);
            }
            Pick::Record => {
                let mut known = RECORD.iter().filter(|(name, _)| *name == chosen);
                draft.record = known.next().and_then(|(_, keep)| *keep);
            }
            Pick::RecordLanguage => draft.record_language = chosen.to_string(),
        }
    }
}

impl CallSettings {
    /// A field with choices, `width` wide.
    pub(super) fn pick(
        &mut self,
        pick: Pick,
        width: f32,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (choices, chosen) = pick.offers(draft);
        if let Some((list, _)) = self.picks.get(&pick) {
            list.update(cx, |list, cx| {
                if list.chosen() != Some(chosen.as_str()) {
                    list.set_choices(choices, cx);
                    list.set_chosen(Some(chosen.into()), cx);
                }
            });
            return div().flex_none().w(px(width)).child(list.clone());
        }
        let list = cx.new(|cx| {
            PickList::new(window, cx)
                .with_size(PickListSize::Regular)
                .with_no_none()
                .with_choices(choices)
                .with_chosen(chosen)
        });
        let of = pick.clone();
        let heard = cx.subscribe(&list, move |this, _, event, cx| {
            if let PickListEvent::Picked(Some(chosen)) = event {
                this.picked(&of, chosen, cx);
            }
        });
        self.picks.insert(pick, (list.clone(), heard));
        div().flex_none().w(px(width)).child(list)
    }

    fn picked(&mut self, pick: &Pick, chosen: &str, cx: &mut Context<Self>) {
        // The first country is the one the number is from.
        let phone = self.found.as_ref().map(|found| &found.number.phone);
        let own = phone.and_then(|phone| country_of_phone(phone));
        self.change(pick.part(), cx, |draft| {
            pick.choose(chosen, draft);
            if draft.button == Button::Some && *pick == Pick::Button && draft.countries.is_empty() {
                draft.countries.extend(own.map(str::to_string));
            }
        });
        let records = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.record.is_some());
        if *pick == Pick::Record && records {
            self.frame.show_end(cx);
        }
    }
}
