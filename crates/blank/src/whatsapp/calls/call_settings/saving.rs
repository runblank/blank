//! Everything on the page is saved as soon as it is changed, one part after the other.

use blank_whatsapp::{FileRef, Refusal, SetCalls, rules::numbers::check_calls};
use gpui::{App, Context};

use super::{
    CallSettings,
    draft::{Draft, Part},
};
use crate::whatsapp::{
    settings::{attempt::DID_NOT_WORK, doing::run},
    write::upload::{UploadEvent, choose_file, local_file},
};

/// Where a refused greeting says what is wrong with it.
pub(super) const GREETING: &str = "voicemail.greeting";

impl CallSettings {
    /// Changes one part of what stands on the page, and saves it.
    pub(super) fn change(
        &mut self,
        part: Part,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Draft),
    ) {
        if let Some(draft) = &mut self.draft {
            change(draft);
        }
        self.refused.retain(|(about, _)| *about != part);
        self.save(cx);
        cx.notify();
    }

    /// The parts that differ from what the number has and that nothing is wrong with.
    fn due(&self) -> Vec<(Part, SetCalls)> {
        let (Some(draft), Some(found)) = (&self.draft, &self.found) else {
            return Vec::new();
        };
        let settings = draft.settings();
        let parts = Part::ALL.into_iter().filter(|part| {
            let refused = self.refused.iter().any(|(about, _)| about == part);
            !refused && draft.is_complete(*part) && !part.same(&settings, &found.calls)
        });
        let sets = parts.map(|part| (part, part.set(&self.number, &settings)));
        sets.filter(|(_, set)| check_calls(set).is_empty())
            .collect()
    }

    /// Saves the next part. The others follow when that is done.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some((part, set)) = self.due().into_iter().next() else {
            if std::mem::take(&mut self.behind) {
                self.read(cx);
            }
            return;
        };
        let Some(sent) = self.draft.as_ref().map(Draft::settings) else {
            return;
        };
        self.saving = true;
        // What is being read could be from before it.
        self.behind |= self.reading.take().is_some();
        run::<SetCalls, _>(&self.frame, &set, cx, move |this, refused, cx| {
            this.saving = false;
            if let Some(found) = &mut this.found {
                match refused.into_iter().next() {
                    None => part.put(&sent, &mut found.calls),
                    Some(refused) => {
                        // A greeting stays to be seen beside what is wrong with it.
                        let stays = refused.at.as_deref() == Some(GREETING);
                        if let Some(draft) = this.draft.as_mut().filter(|_| !stays) {
                            draft.take(part, &found.calls);
                        }
                        this.refused.push((part, refused));
                    }
                }
            }
            this.save(cx);
            cx.notify();
        });
    }

    /// Saves what was typed last, when the page is left before that happened.
    pub(super) fn left(&mut self, cx: &mut App) {
        let due = self.due().into_iter();
        let Some(set) = due.map(|(_, set)| set).reduce(both) else {
            return;
        };
        let store = self.frame.store().map(|store| store.read(cx));
        if let Some(saved) = store.and_then(|store| store.whatsapp_do::<SetCalls>(&set, cx)) {
            saved.detach();
        }
    }
}

/// Two changes in one.
fn both(one: SetCalls, other: SetCalls) -> SetCalls {
    SetCalls {
        number: one.number,
        on: one.on.or(other.on),
        hours: one.hours.or(other.hours),
        special_days: one.special_days.or(other.special_days),
        button_for: one.button_for.or(other.button_for),
        voicemail: one.voicemail.or(other.voicemail),
        offer_call_back: one.offer_call_back.or(other.offer_call_back),
        record: one.record.or(other.record),
        only_these_days: one.only_these_days || other.only_these_days,
    }
}

impl CallSettings {
    /// Asks for the business's own greeting and hands it over to the workspace.
    pub(super) fn choose_greeting(&mut self, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        cx.spawn(async move |this, cx| {
            let file = asked.await.and_then(|path| local_file(&path))?;
            this.update(cx, |this, cx| this.take_greeting(file, cx))
                .ok()
        })
        .detach();
    }

    fn take_greeting(&mut self, file: FileRef, cx: &mut Context<Self>) {
        self.refused.retain(|(part, _)| *part != Part::Voicemail);
        self.uploads
            .update(cx, |uploads, cx| uploads.start(&file, cx));
        self.arriving = Some(file);
        cx.notify();
    }

    /// The workspace has the greeting, or could not take it.
    pub(super) fn greeting_came(&mut self, event: &UploadEvent, cx: &mut Context<Self>) {
        let (UploadEvent::Arrived(from, _) | UploadEvent::Failed(from)) = event;
        let asked = self.arriving.as_ref().and_then(|file| file.path.as_ref());
        if asked != Some(from) {
            return;
        }
        self.arriving = None;
        match event {
            UploadEvent::Arrived(_, file) => {
                let file = file.clone();
                // The server finds out how long it is.
                self.change(Part::Voicemail, cx, |draft| {
                    draft.recording = Some((file, 0));
                });
            }
            UploadEvent::Failed(_) => {
                let refused = Refusal::at(GREETING, DID_NOT_WORK);
                self.refused.push((Part::Voicemail, refused));
                cx.notify();
            }
        }
    }
}
