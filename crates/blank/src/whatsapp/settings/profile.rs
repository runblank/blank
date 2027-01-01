//! What customers see of the business, and how to change it.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound},
};
use blank_theme::ActiveTheme;
use blank_ui::whatsapp::{Page, Profile as Seen};
use blank_ui::{Button, PickChoice, PickList, PickListEvent, PickListSize, TextStyles};
use blank_whatsapp::{
    FileRef, Fix, Refusal, SaveNumber, SetProfile, business_categories,
    rules::{
        address::{is_full_address, lacks_only_scheme},
        numbers::{
            LONGEST_ABOUT, LONGEST_ADDRESS, LONGEST_DESCRIPTION, LONGEST_EMAIL, LONGEST_WEBSITE,
            check_profile,
        },
    },
};
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::attempt::DID_NOT_WORK;
use super::doing::run;
use crate::whatsapp::{
    Frame, PlaceView,
    chats::Files,
    frame::first_why,
    parts::{
        FileField, FormArea, FormCell, FormFieldEvent, FormText, Mistakes, Notice, NoticeSign,
        form_page, form_section, phone, phone_side, written_phone,
    },
    write::upload::{UploadEvent, Uploads, choose_file, local_file},
};

/// The fields by the names their mistakes go by.
const NAME: &str = "profile.name";
const EMAIL: &str = "profile.email";
const WEBSITES: [&str; 2] = ["profile.websites.0", "profile.websites.1"];

/// What a photo can be, by how its file ends.
const PHOTO_ENDINGS: [&str; 3] = ["jpg", "jpeg", "png"];
const NO_PICTURE: &str = "Choose a JPG or PNG picture.";

/// The business profile of one number.
pub struct ProfileView {
    frame: Frame,
    number: String,
    /// How the number stands, once the server has said.
    was: Option<NumberFound>,
    form: Option<Form>,
    mistakes: Mistakes,
    saving: bool,
    /// It is saved as soon as the workspace has the photo.
    waits_for_photo: bool,
    /// What was refused when it was saved, until something is typed.
    refused: Vec<Refusal>,
    /// A photo that was chosen for it. Until the workspace has it, it is known by where it
    /// lies on this computer.
    photo: Option<FileRef>,
    /// The file chosen last isn't a picture. The photo stays as it was.
    no_picture: Option<Refusal>,
    uploads: Entity<Uploads>,
    /// Where the photo customers see now comes from.
    files: Entity<Files>,
    _heard: [Subscription; 3],
    _reading: Option<Task<()>>,
}

/// The fields, made when the window first draws what the server said.
struct Form {
    name: Entity<FormText>,
    category: Entity<PickList>,
    about: Entity<FormText>,
    description: Entity<FormArea>,
    email: Entity<FormText>,
    address: Entity<FormText>,
    websites: [Entity<FormText>; 2],
    _heard: Vec<Subscription>,
}

impl ProfileView {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let uploads = cx.new(|_| Uploads::new(frame.store().cloned()));
        let uploaded = cx.subscribe(&uploads, |this, _, event, cx| this.photo_came(event, cx));
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let looked = cx.observe(&uploads, |_, _, cx| cx.notify());
        let fetched = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            number,
            was: None,
            form: None,
            mistakes: Mistakes::default(),
            saving: false,
            waits_for_photo: false,
            refused: Vec::new(),
            photo: None,
            no_picture: None,
            uploads,
            files,
            _heard: [uploaded, looked, fetched],
            _reading: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = ByName {
            name: self.number.clone(),
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_ask::<call::WhatsAppNumber>(asked, cx));
        let Some(asked) = asked else {
            return;
        };
        self._reading = Some(cx.spawn(async move |this, cx| {
            if let Ok(Some(found)) = asked.await {
                this.update(cx, |this, cx| {
                    this.was = Some(found);
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// Makes the fields with what the profile holds now.
    fn make_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = self.was.as_ref().map(|was| was.profile.clone()) else {
            return;
        };
        let mut heard = Vec::new();
        let mut field =
            |key, text: &str, max: usize, counted, window: &mut Window, cx: &mut Context<Self>| {
                let field = cx.new(|cx| {
                    let mut field = match counted {
                        true => FormText::counted(max, window, cx),
                        false => {
                            FormText::with_input(window, cx, |input| input.with_max_length(max))
                        }
                    };
                    field.set_text(text, cx);
                    field
                });
                heard.push(cx.subscribe(&field, move |this, field, event, cx| {
                    let filled = !field.read(cx).text(cx).is_empty();
                    this.changed(key, filled, *event, cx);
                }));
                field
            };
        let name = was.name_in_review.as_ref().unwrap_or(&was.name);
        let website = |at: usize| was.websites.get(at).cloned().unwrap_or_default();
        let name = field(NAME, name, LONGEST_ADDRESS, false, window, cx);
        let about = field("about", &was.about, LONGEST_ABOUT, true, window, cx);
        let email = field(EMAIL, &was.email, LONGEST_EMAIL, false, window, cx);
        let address = field("address", &was.address, LONGEST_ADDRESS, true, window, cx);
        let websites = [0, 1].map(|at| {
            field(
                WEBSITES[at],
                &website(at),
                LONGEST_WEBSITE,
                false,
                window,
                cx,
            )
        });
        let description = cx.new(|cx| {
            let mut area = FormArea::new(128.0, LONGEST_DESCRIPTION, window, cx);
            area.set_text(&was.description, cx);
            area
        });
        heard.push(cx.observe(&description, |_, _, cx| cx.notify()));
        let category = cx.new(|cx| {
            let choices = business_categories().map(|kind| PickChoice::new(kind, kind));
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_choices(choices.collect())
                .with_chosen(was.category.clone())
        });
        heard.push(cx.subscribe(&category, |_, _, _: &PickListEvent, cx| cx.notify()));
        self.form = Some(Form {
            name,
            category,
            about,
            description,
            email,
            address,
            websites,
            _heard: heard,
        });
    }
}

impl ProfileView {
    /// The profile as it stands in the fields, with both website fields.
    fn filled(&self, cx: &Context<Self>) -> Option<SetProfile> {
        let form = self.form.as_ref()?;
        let text = |field: &Entity<FormText>| field.read(cx).text(cx).trim().to_string();
        Some(SetProfile {
            name: Some(text(&form.name)),
            category: form.category.read(cx).chosen().map(str::to_string),
            photo: None,
            about: Some(text(&form.about)),
            description: Some(form.description.read(cx).text(cx).trim().to_string()),
            address: Some(text(&form.address)),
            email: Some(text(&form.email)),
            websites: Some(form.websites.iter().map(text).collect()),
        })
    }

    /// Somebody types in a field, paused or left it.
    fn changed(
        &mut self,
        key: &'static str,
        filled: bool,
        event: FormFieldEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            FormFieldEvent::Changed => {
                self.mistakes.typed(key);
                self.refused.clear();
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(key, filled),
            FormFieldEvent::VariableWanted | FormFieldEvent::Removed => {}
        }
        self.check(cx);
    }

    /// Finds again what is wrong, and marks the fields.
    fn check(&mut self, cx: &mut Context<Self>) {
        if let Some(profile) = self.filled(cx) {
            let mut wrong = wrong(&profile);
            let refused = self.refused.iter().filter(|one| self.has_field(one));
            wrong.extend(refused.cloned());
            self.mistakes.set(wrong);
        }
        self.mark_fields(cx);
    }

    fn mark_fields(&mut self, cx: &mut Context<Self>) {
        for key in [NAME, EMAIL, WEBSITES[0], WEBSITES[1]] {
            let bad = self.mistakes.is_bad(key);
            if let Some(field) = self.field(key) {
                field.update(cx, |field, cx| field.set_bad(bad, cx));
            }
        }
        cx.notify();
    }

    fn field(&self, key: &str) -> Option<Entity<FormText>> {
        let form = self.form.as_ref()?;
        let field = match key {
            NAME => &form.name,
            EMAIL => &form.email,
            key if key == WEBSITES[0] => &form.websites[0],
            key if key == WEBSITES[1] => &form.websites[1],
            _ => return None,
        };
        Some(field.clone())
    }

    /// Whether what was refused belongs to one of the fields.
    fn has_field(&self, refused: &Refusal) -> bool {
        let at = refused.at.as_deref();
        at.and_then(|at| self.field(at)).is_some()
    }

    /// Brings the first field with a mistake into sight. Returns whether there was one.
    fn go_to_mistake(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(first) = self.mistakes.submit().map(|first| first.at.clone()) else {
            return false;
        };
        if let Some(field) = first.and_then(|key| self.field(&key)) {
            window.focus(&field.focus_handle(cx), cx);
        }
        self.mark_fields(cx);
        true
    }

    /// What was changed. What stays as it was is missing.
    fn changes(&self, cx: &Context<Self>) -> Option<SetProfile> {
        let (now, was) = (self.filled(cx)?, &self.was.as_ref()?.profile);
        let changed = |now: Option<String>, was: &String| now.filter(|now| now != was);
        let websites = now.websites.map(|mut websites| {
            websites.retain(|website| !website.is_empty());
            websites
        });
        Some(SetProfile {
            name: changed(now.name, was.name_in_review.as_ref().unwrap_or(&was.name)),
            category: changed(now.category, &was.category),
            photo: self.photo.as_ref().and_then(|photo| photo.path.clone()),
            about: changed(now.about, &was.about),
            description: changed(now.description, &was.description),
            address: changed(now.address, &was.address),
            email: changed(now.email, &was.email),
            websites: websites.filter(|websites| *websites != was.websites),
        })
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refused.clear();
        self.check(cx);
        if self.saving || self.form.is_none() || self.go_to_mistake(window, cx) {
            return;
        }
        self.send(cx);
    }

    /// Sends what was changed, once the workspace has the photo.
    fn send(&mut self, cx: &mut Context<Self>) {
        let uploads = self.uploads.read(cx);
        self.waits_for_photo = self.photo.as_ref().is_some_and(|photo| !uploads.has(photo));
        self.saving = self.waits_for_photo;
        cx.notify();
        if self.waits_for_photo {
            return;
        }
        let Some(profile) = self.changes(cx) else {
            return;
        };
        if profile == SetProfile::default() {
            self.frame.back(cx);
            return;
        }
        self.saving = true;
        let with = SaveNumber {
            number: self.number.clone(),
            profile: Some(profile),
            ..SaveNumber::default()
        };
        run::<SaveNumber, _>(&self.frame, &with, cx, |this, refused, cx| {
            this.saving = false;
            if refused.is_empty() {
                this.frame.back(cx);
                return;
            }
            this.refused = refused;
            this.check(cx);
        });
        cx.notify();
    }
}

impl ProfileView {
    /// The photo customers see now.
    fn old_photo(&self) -> Option<&FileRef> {
        self.was.as_ref()?.profile.photo.as_ref()
    }

    /// Asks for a photo and hands it over to the workspace.
    fn choose_photo(&mut self, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        cx.spawn(async move |this, cx| {
            let photo = asked.await.and_then(|path| local_file(&path))?;
            this.update(cx, |this, cx| this.take_photo(photo, cx)).ok()
        })
        .detach();
    }

    fn take_photo(&mut self, photo: FileRef, cx: &mut Context<Self>) {
        let ending = photo.name.rsplit_once('.').map(|(_, ending)| ending);
        let fits = |one: &&str| ending.is_some_and(|ending| ending.eq_ignore_ascii_case(one));
        if self.saving {
            return;
        }
        let is_picture = PHOTO_ENDINGS.iter().any(fits);
        self.no_picture = (!is_picture).then(|| Refusal::new(NO_PICTURE));
        cx.notify();
        if !is_picture {
            return;
        }
        self.uploads.update(cx, |uploads, cx| {
            if let Some(old) = &self.photo {
                uploads.stop(old);
            }
            uploads.look(&photo, cx);
            uploads.start(&photo, cx);
        });
        self.photo = Some(photo);
        self.refused.clear();
    }

    /// The workspace has the photo, or could not take it.
    fn photo_came(&mut self, event: &UploadEvent, cx: &mut Context<Self>) {
        let (UploadEvent::Arrived(from, _) | UploadEvent::Failed(from)) = event;
        let mine = self.photo.as_ref().and_then(|photo| photo.path.as_ref());
        if mine != Some(from) {
            return;
        }
        match event {
            UploadEvent::Arrived(_, photo) => {
                self.photo = Some(photo.clone());
                if self.waits_for_photo {
                    self.send(cx);
                }
            }
            UploadEvent::Failed(_) => {
                self.photo = None;
                self.refused = vec![Refusal::new(DID_NOT_WORK)];
                (self.saving, self.waits_for_photo) = (false, false);
            }
        }
        cx.notify();
    }
}

/// Everything that is wrong with what stands in the fields.
fn wrong(profile: &SetProfile) -> Vec<Refusal> {
    let mut wrong = check_profile(profile);
    let websites = profile.websites.iter().flatten();
    for (at, website) in WEBSITES.into_iter().zip(websites) {
        let here = |one: &&mut Refusal| one.at.as_deref() == Some(at) && !is_full_address(website);
        if lacks_only_scheme(website)
            && let Some(refusal) = wrong.iter_mut().find(here)
        {
            refusal.fix = Some(Fix::AddHttps);
        }
    }
    wrong
}

impl PlaceView for ProfileView {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let to_fix = self.mistakes.to_fix();
        let refused = self.refused.iter().find(|one| !self.has_field(one));
        let words: Option<SharedString> = match refused {
            Some(refused) => Some(refused.why.clone().into()),
            None => (to_fix > 0).then(|| format!("{to_fix} to fix").into()),
        };
        let words = words.map(|words| {
            div()
                .id("profile-to-fix")
                .mr(px(2.0))
                .text_strong()
                .text_color(cx.theme().colors.bad)
                .cursor_pointer()
                .hover(|style| style.underline())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.go_to_mistake(window, cx);
                }))
                .child(words)
                .into_any_element()
        });
        let save = Button::new("profile-save", "Save")
            .working(self.saving)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        words.into_iter().chain([save.into_any_element()]).collect()
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.saving.then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl ProfileView {
    /// The sections of the form.
    fn sections(&self, form: &Form, cx: &mut Context<Self>) -> [Div; 3] {
        let cell =
            |label: &'static str, key: &str| FormCell::new(label).mistakes(self.mistakes.at(key));
        let old = self.was.as_ref().map(|was| was.profile.name.clone());
        let now = form.name.read(cx).text(cx).trim().to_string();
        let in_review = old.filter(|old| *old != now && !now.is_empty()).map(|old| {
            let words = format!("Meta checks a new name first. Until then, customers see {old}.");
            div()
                .mt(px(8.0))
                .child(Notice::new(words).sign(NoticeSign::Clock))
        });
        let website = |at: usize, label| {
            let field = form.websites[at].clone();
            let fix = field.clone();
            cell(label, WEBSITES[at])
                .on_fix(move |_, _, cx| {
                    fix.update(cx, |field, cx| {
                        let text = format!("https://{}", field.text(cx).trim());
                        field.set_text(&text, cx);
                    });
                })
                .child(field)
        };
        let chosen = self.photo.as_ref().or(self.old_photo());
        let choose = cx.listener(|this, _, _, cx| this.choose_photo(cx));
        let photo = FileField::new("profile-photo", choose)
            .empty("No photo yet")
            .name(chosen.map(|photo| photo.name.clone()))
            .bad(self.no_picture.is_some());
        let photo = FormCell::new("Photo")
            .mistakes(&self.no_picture)
            .child(photo);
        [
            form_section(true, cx)
                .child(
                    cell("Name customers see", NAME)
                        .child(form.name.clone())
                        .children(in_review),
                )
                .child(FormCell::new("Category").child(form.category.clone()))
                .child(photo),
            form_section(false, cx)
                .child(
                    FormCell::new("About")
                        .optional()
                        .columns(4)
                        .child(form.about.clone()),
                )
                .child(
                    FormCell::new("Description")
                        .optional()
                        .columns(4)
                        .child(form.description.clone()),
                ),
            form_section(false, cx)
                .child(cell("Email", EMAIL).child(form.email.clone()))
                .child(
                    FormCell::new("Address")
                        .optional()
                        .child(form.address.clone()),
                )
                .child(website(0, "Website"))
                .child(website(1, "Second website").optional()),
        ]
    }
}

impl ProfileView {
    /// What a customer sees who opens the business in their phone, as it is filled in now.
    fn phone(&self, cx: &Context<Self>) -> Option<Div> {
        let (profile, number) = (self.filled(cx)?, &self.was.as_ref()?.number);
        let text = |field: Option<String>| field.unwrap_or_default();
        let (uploads, old) = (self.uploads.read(cx), self.old_photo());
        let chosen = self.photo.as_ref().and_then(|new| uploads.picture(new));
        let picture = chosen.or_else(|| Files::picture(&self.files, old?, cx));
        let seen = Seen {
            photo: self.photo.as_ref().or(old).cloned(),
            tick: number.blue_tick,
            username: number.username.clone().unwrap_or_default(),
            number: written_phone(&number.phone),
            description: text(profile.description),
            category: text(profile.category),
            address: text(profile.address),
            email: text(profile.email),
            websites: profile.websites.unwrap_or_default(),
            about: text(profile.about),
        };
        let phone = phone("profile-phone", text(profile.name));
        let phone = phone.pictures(move |_| picture.clone());
        Some(phone_side(phone.page(Page::Profile(seen)), cx))
    }
}

impl Render for ProfileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.form.is_none() {
            self.make_form(window, cx);
        }
        let page = div().flex().flex_1().min_h_0();
        let Some(form) = &self.form else {
            return page;
        };
        page.child(form_page().children(self.sections(form, cx)))
            .children(self.phone(cx))
    }
}
