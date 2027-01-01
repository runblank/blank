//! What customers see of the business, and how to change it.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, PickChoice, PickList, PickListEvent, PickListSize, TextStyles};
use blank_whatsapp::{
    Fix, Refusal, SaveNumber, SetProfile, business_categories,
    rules::{
        address::{is_full_address, lacks_only_scheme},
        numbers::{
            LONGEST_ABOUT, LONGEST_ADDRESS, LONGEST_DESCRIPTION, LONGEST_EMAIL, LONGEST_WEBSITE,
            check_profile,
        },
    },
};
use gpui::{
    AnyElement, Context, Div, Entity, Focusable, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};

use super::doing::run;
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{
        FormArea, FormCell, FormFieldEvent, FormText, Mistakes, Notice, NoticeSign, form_page,
        form_section,
    },
};

/// The fields by the names their mistakes go by.
const NAME: &str = "profile.name";
const EMAIL: &str = "profile.email";
const WEBSITES: [&str; 2] = ["profile.websites.0", "profile.websites.1"];

/// The business profile of one number.
pub struct ProfileView {
    frame: Frame,
    number: String,
    /// How the number stands, once the server has said.
    was: Option<NumberFound>,
    form: Option<Form>,
    mistakes: Mistakes,
    saving: bool,
    /// What the server refused when it was saved, until something is typed.
    refused: Vec<Refusal>,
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
        let mut this = Self {
            frame,
            number,
            was: None,
            form: None,
            mistakes: Mistakes::default(),
            saving: false,
            refused: Vec::new(),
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
            photo: None,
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
        [
            form_section(true, cx)
                .child(
                    cell("Name customers see", NAME)
                        .child(form.name.clone())
                        .children(in_review),
                )
                .child(FormCell::new("Category").child(form.category.clone())),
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
    }
}
