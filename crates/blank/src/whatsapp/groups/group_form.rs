//! Making and changing a group.

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, Number},
};
use blank_ui::PickListEvent;
use blank_whatsapp::{
    FileRef, Refusal, SaveGroup,
    rules::groups::{check_group, wrong_photo},
    stops,
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*,
};

use super::group_fields::{GroupFields, NAME, PHOTO, group_phone, no_number};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    chats::Files,
    links::{
        form::{Form, Progress},
        one::read_shown_name,
    },
    parts::{ask, form_page, phone_side},
    write::{
        send::did_not_work,
        upload::{UploadEvent, Uploads, choose_file, local_file, measured},
    },
};

/// The form of a group.
pub struct GroupForm {
    frame: Frame,
    /// The id of the group that is changed. Missing for a new one.
    was: Option<String>,
    /// That group, once it is read.
    group: Option<Group>,
    progress: Progress,
    /// Made when the window first draws what the group holds.
    pub(super) fields: Option<(GroupFields, [Subscription; 3])>,
    /// A photo that was chosen. Until the workspace has it, it is known by where it lies on
    /// this computer.
    photo: Option<FileRef>,
    /// Why the last photo somebody chose was not taken.
    wrong_photo: Option<Refusal>,
    /// It is saved as soon as the workspace has the photo.
    waits_for_photo: bool,
    choosing: Option<Task<()>>,
    uploads: Entity<Uploads>,
    /// Where the photo of the group that is changed comes from.
    files: Entity<Files>,
    /// The name customers see above the chat.
    business: String,
    _reading: Option<Task<()>>,
    reading_name: Option<Task<()>>,
    _heard: [Subscription; 3],
}

impl GroupForm {
    pub fn new(group: Option<String>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let came = |this: &mut Self, group: Option<Group>, cx: &mut Context<Self>| {
            if group.is_none() {
                this.frame.back(cx);
            }
            this.group = group;
            cx.notify();
        };
        let was = group.clone().map(|id| GroupOf { id });
        let reading = was.and_then(|was| ask::<call::WhatsAppGroup, _>(&frame, was, cx, came));
        let uploads = cx.new(|_| Uploads::new(frame.store().cloned()));
        let files = cx.new(|_| Files::new(frame.store().cloned()).filling(60.0, 60.0));
        let heard = [
            cx.subscribe(&uploads, |this, _, event, cx| this.photo_came(event, cx)),
            cx.observe(&uploads, |_, _, cx| cx.notify()),
            cx.observe(&files, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            frame,
            was: group,
            group: None,
            progress: Progress::default(),
            fields: None,
            photo: None,
            wrong_photo: None,
            waits_for_photo: false,
            choosing: None,
            uploads,
            files,
            business: String::new(),
            _reading: reading,
            reading_name: None,
            _heard: heard,
        };
        this.read_name(None, cx);
        this
    }

    fn read_name(&mut self, number: Option<String>, cx: &mut Context<Self>) {
        self.reading_name =
            read_shown_name(&self.frame, number, cx, |this: &mut Self, name, cx| {
                this.business = name;
                cx.notify();
            });
    }

    /// The numbers of the business. Empty until they are known.
    fn numbers<'a>(&self, cx: &'a App) -> &'a [Number] {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        standing.map_or(&[], |standing| &standing.numbers)
    }

    /// A new group needs a number that can have one, and there is none.
    fn has_no_number(&self, cx: &App) -> bool {
        let numbers = self.numbers(cx);
        self.was.is_none() && !numbers.is_empty() && !numbers.iter().any(can_have)
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = self.numbers(cx).iter().filter(|number| can_have(number));
        let numbers: Vec<String> = numbers.map(|number| number.name.clone()).collect();
        let waits = self.was.is_some() && self.group.is_none();
        if waits || (self.was.is_none() && numbers.is_empty()) {
            return;
        }
        let fields = GroupFields::new(self.group.as_ref(), numbers, window, cx);
        let heard = [
            cx.subscribe(&fields.name, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(NAME, filled, *event, cx);
            }),
            cx.observe(&fields.about, |_, _, cx| cx.notify()),
            cx.subscribe(&fields.number, |this, list, _: &PickListEvent, cx| {
                let number = list.read(cx).chosen().map(str::to_string);
                this.read_name(number, cx);
            }),
        ];
        let number = fields.number.read(cx).chosen().map(str::to_string);
        self.fields = Some((fields, heard));
        self.read_name(number, cx);
    }

    /// Lets in only the people somebody approves, or everybody with the link.
    pub(super) fn set_joining(&mut self, approved: bool, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &mut self.fields {
            fields.approved = approved;
            cx.notify();
        }
    }
}

/// Meta allows groups only for a number with the blue tick that is not on a phone.
fn can_have(number: &Number) -> bool {
    number.blue_tick && !number.on_phone
}

impl GroupForm {
    /// Asks for a photo and hands it over to the workspace when it fits.
    pub(super) fn choose_photo(&mut self, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        self.choosing = Some(cx.spawn(async move |this, cx| {
            let Some(photo) = asked.await.and_then(|path| local_file(&path)) else {
                return;
            };
            let photo = cx.background_spawn(async move { measured(photo) }).await;
            this.update(cx, |this, cx| this.take_photo(photo, cx)).ok();
        }));
    }

    fn take_photo(&mut self, photo: FileRef, cx: &mut Context<Self>) {
        if self.progress.is_saving() {
            return;
        }
        self.wrong_photo = wrong_photo(&photo);
        self.progress.mistakes.reached(PHOTO);
        if self.wrong_photo.is_none() {
            self.uploads.update(cx, |uploads, cx| {
                if let Some(old) = &self.photo {
                    uploads.stop(old);
                }
                uploads.look(&photo, cx);
                uploads.start(&photo, cx);
            });
            self.photo = Some(photo);
        }
        self.check(cx);
    }

    /// The workspace has the photo, or could not take it.
    fn photo_came(&mut self, event: &UploadEvent, cx: &mut Context<Self>) {
        let (UploadEvent::Arrived(from, _) | UploadEvent::Failed(from)) = event;
        let mine = self.photo.as_ref().and_then(|photo| photo.path.as_ref());
        if mine != Some(from) {
            return;
        }
        let waited = std::mem::take(&mut self.waits_for_photo);
        match event {
            UploadEvent::Arrived(_, photo) => {
                self.photo = Some(photo.clone());
                if waited {
                    self.send(cx);
                }
            }
            UploadEvent::Failed(_) => {
                self.photo = None;
                self.progress.saving = None;
                self.progress.refused = vec![did_not_work()];
                self.check(cx);
            }
        }
        cx.notify();
    }

    /// Saves the group, once the workspace has the photo.
    fn send(&mut self, cx: &mut Context<Self>) {
        let uploads = self.uploads.read(cx);
        self.waits_for_photo = self.photo.as_ref().is_some_and(|photo| !uploads.has(photo));
        cx.notify();
        if self.waits_for_photo {
            self.progress.saving = Some(Task::ready(()));
            return;
        }
        let with = self.filled(cx);
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_do::<SaveGroup>(&with, cx));
        self.progress.saving = Some(cx.spawn(async move |this, cx| {
            let done = match asked {
                Some(asked) => asked.await.ok(),
                None => None,
            };
            this.update(cx, |this, cx| {
                this.progress.saving = None;
                this.progress.refused = match done {
                    Some(done) => match done.gave {
                        Some(saved) => return this.made_group(saved.group, cx),
                        None if stops(&done.refused) => {
                            let refused = done.refused.into_iter();
                            refused.filter(|refused| !refused.warns).collect()
                        }
                        None => vec![did_not_work()],
                    },
                    None => vec![did_not_work()],
                };
                this.check(cx);
            })
            .ok();
        }));
    }

    /// Goes on to the chat of a new group, with who is in it beside it.
    fn made_group(&mut self, group: String, cx: &mut Context<Self>) {
        match self.was {
            Some(_) => self.saved(cx),
            None => self.frame.open(Place::GroupInfo { group }, cx),
        }
    }
}

impl Form for GroupForm {
    type Saves = SaveGroup;

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn progress(&mut self) -> &mut Progress {
        &mut self.progress
    }

    fn made(&self) -> &Progress {
        &self.progress
    }

    fn wrong(&self, cx: &App) -> Vec<Refusal> {
        let mut wrong = check_group(&self.filled(cx));
        wrong.extend(self.wrong_photo.clone());
        wrong
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SaveGroup {
        let Some((fields, _)) = &self.fields else {
            return SaveGroup::default();
        };
        let uploads = self.uploads.read(cx);
        let photo = self.photo.as_ref().filter(|photo| uploads.has(photo));
        SaveGroup {
            group: self.was.clone(),
            photo: photo.and_then(|photo| photo.path.clone()),
            ..fields.filled(cx)
        }
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.frame.back(cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A photo that doesn't fit was not taken, so it holds nothing up.
        self.wrong_photo = None;
        self.progress.refused.clear();
        self.check(cx);
        let busy = self.fields.is_none() || self.progress.is_saving();
        if !busy && !self.go_to_mistake(window, cx) {
            self.send(cx);
        }
    }
}

impl PlaceView for GroupForm {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.has_no_number(cx) {
            return Vec::new();
        }
        let words = match self.was {
            Some(_) => "Save",
            None => "Make group",
        };
        self.save_button(words, false, cx)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.progress.is_saving().then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.progress.why()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for GroupForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().flex_1().min_w_0().min_h_0();
        if self.has_no_number(cx) {
            let phone = group_phone(&self.business, "", "", None, false);
            return row
                .child(form_page().child(no_number(&self.frame, self.numbers(cx), cx)))
                .child(phone_side(phone, cx));
        }
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let old = self.group.as_ref().and_then(|group| group.photo.as_ref());
        let chosen = self.photo.as_ref();
        let picture = chosen.and_then(|photo| self.uploads.read(cx).picture(photo));
        let picture = picture.or_else(|| {
            let old = old.filter(|_| chosen.is_none())?;
            Files::picture(&self.files, old, cx)
        });
        let phone = fields.phone(&self.business, picture, cx);
        let name = chosen.or(old).map(|photo| photo.name.clone());
        let mistakes = &self.progress.mistakes;
        let sections = fields.sections(mistakes, name, self.was.is_some(), cx);
        row.child(form_page().children(sections))
            .child(phone_side(phone, cx))
    }
}
