//! Making a template from a ready one.

use std::collections::HashMap;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, TemplateOf, WhatsAppNews},
};
use blank_ui::{Button, PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::{
    ButtonKind, LANGUAGES, Refusal, SaveTemplate, Template,
    rules::{
        address::LONGEST_ADDRESS,
        template::{Known, LONGEST_NAME, check},
    },
};
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*,
};

use super::{
    about::name_letter,
    asking::{ask, ask_until_it_comes},
    beside::{business_name, country_code},
    button_row::LONGEST_PHONE,
    draft::{key_of, named, own_name},
    notices,
    submit::{Submitted, save_and_submit},
    to_fix::to_fix,
    words::{of_button, read, write},
};
use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey,
    frame::first_why,
    parts::{
        FormCell, FormFieldEvent, FormText, Mistakes, form_page, form_section, phone_side,
        template_phone,
    },
};

/// The short form that makes a ready template the owner's own: its name, its language, and
/// where its buttons lead. Its words stay, so Meta approves it at once.
pub struct UseReady {
    frame: Frame,
    /// Missing until the ready one was read.
    template: Option<Template>,
    /// The name customers see over the phone's chat.
    business: String,
    /// The calling code of the business.
    country: &'static str,
    /// A name and a language that another template has.
    taken: Option<TemplateKey>,
    /// Kept in the workspace under this name, but not at Meta yet.
    kept: Option<TemplateKey>,
    mistakes: Mistakes,
    /// What stood in the way, when that belongs to no field.
    refused: Vec<Refusal>,
    making: Option<Task<()>>,
    /// The first field that has to be put right is held with the next picture.
    first_wanted: bool,
    fields: HashMap<String, (Entity<FormText>, Subscription)>,
    language: Option<(Entity<PickList>, Subscription)>,
}

impl UseReady {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let asked = named(&name);
        ask_until_it_comes::<call::WhatsAppReadyTemplates, _>(
            &frame,
            asked,
            cx,
            move |this, found, cx| {
                let mut rows = found.rows.into_iter();
                if let Some(ready) = rows.find(|ready| ready.template.name == name) {
                    this.template = Some(Template {
                        name: own_name(&name).to_string(),
                        language: "English".to_string(),
                        ready: Some(name),
                        ..ready.template
                    });
                    this.mistakes.reached("name");
                    this.look_for_name(cx);
                }
            },
        );
        let mut this = Self {
            frame,
            template: None,
            business: String::new(),
            country: "",
            taken: None,
            kept: None,
            mistakes: Mistakes::default(),
            refused: Vec::new(),
            making: None,
            first_wanted: false,
            fields: HashMap::new(),
            language: None,
        };
        this.read_business(cx);
        this
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, account, cx| {
            if let Some(account) = account {
                this.business = business_name(&account);
                this.country = country_code(&account).unwrap_or_default();
                this.check();
                cx.notify();
            }
        });
    }

    /// Looks whether the name is free.
    fn look_for_name(&mut self, cx: &mut Context<Self>) {
        self.check();
        cx.notify();
        let Some(key) = self.template.as_ref().map(key_of) else {
            return;
        };
        let asked = TemplateOf {
            name: key.name.clone(),
            language: key.language.clone(),
        };
        ask::<call::WhatsAppTemplate, _>(&self.frame, asked, cx, move |this, found, cx| {
            if this.template.as_ref().map(key_of).as_ref() == Some(&key) {
                this.taken = found
                    .map(|_| key)
                    .filter(|key| this.kept.as_ref() != Some(key));
                this.check();
                cx.notify();
            }
        });
    }

    /// Looks at what is wrong with the name and with where the buttons lead. The rest is
    /// Meta's own.
    fn check(&mut self) {
        let Some(template) = &self.template else {
            return;
        };
        let known = Known {
            name_taken: self.taken.as_ref() == Some(&key_of(template)),
            country: self.country,
            ..Known::default()
        };
        let mut wrong = check(template, &known);
        wrong.retain(|refusal| {
            refusal
                .at
                .as_deref()
                .is_some_and(|at| is_asked(template, at))
        });
        for refusal in &mut wrong {
            // A name has to be there from the start.
            refusal.empty &= refusal.at.as_deref() != Some("name");
        }
        self.mistakes.set(wrong);
    }

    fn field_said(&mut self, at: &str, event: FormFieldEvent, cx: &mut Context<Self>) {
        let field = self.fields.get(at).map(|(field, _)| field);
        let Some((field, template)) = field.zip(self.template.as_mut()) else {
            return;
        };
        let words = field.read(cx).text(cx).to_string();
        if event != FormFieldEvent::Changed || read(template, at).is_none_or(|it| it == words) {
            return;
        }
        write(template, at, words);
        self.mistakes.reached(at);
        match at {
            "name" => self.look_for_name(cx),
            _ => self.check(),
        }
        cx.notify();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let store = self.frame.store().cloned();
        let Some((template, store)) = self.template.clone().zip(store) else {
            return;
        };
        if self.making.is_some() {
            return;
        }
        self.refused.clear();
        cx.notify();
        if self.mistakes.submit().is_some() {
            self.first_wanted = true;
            return;
        }
        let key = key_of(&template);
        let was = self.kept.clone();
        let save = SaveTemplate {
            was: was.map(|was| (was.name, was.language)),
            ..SaveTemplate::from_form(template)
        };
        self.making = Some(cx.spawn(async move |this, cx| {
            let made = save_and_submit(&store, save, cx).await;
            this.update(cx, |this, cx| {
                this.making = None;
                match made {
                    Ok(Submitted::Sent) => this.frame.open(Place::Template { template: key }, cx),
                    Ok(Submitted::Kept(saved, mut refused)) => {
                        refused.extend(saved.mistakes);
                        this.sent_back(key, refused);
                    }
                    Err(refused) => this.say(refused),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The workspace found something that could not be known here.
    fn sent_back(&mut self, key: TemplateKey, mut wrong: Vec<Refusal>) {
        self.kept = Some(key);
        self.taken = None;
        wrong.retain(|refusal| !refusal.warns);
        self.say(wrong);
        self.first_wanted = true;
    }

    /// Says what stood in the way: under its field, or over the fields.
    fn say(&mut self, wrong: Vec<Refusal>) {
        let Some(template) = &self.template else {
            return;
        };
        let asked = |it: &Refusal| it.at.as_deref().is_some_and(|at| is_asked(template, at));
        let (here, other) = wrong.into_iter().partition(asked);
        self.mistakes.set(here);
        self.refused = other;
    }

    /// Holds the first field that has to be put right, when that is wanted.
    fn follow_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = std::mem::take(&mut self.first_wanted);
        let first = self.mistakes.first().filter(|_| wanted);
        let first = first.and_then(|first| first.at.as_ref());
        if let Some((field, _)) = first.and_then(|at| self.fields.get(at)) {
            let focus = field.focus_handle(cx);
            window.focus(&focus, cx);
        }
    }
}

/// Whether the field `at` is one of those that are asked for.
fn is_asked(template: &Template, at: &str) -> bool {
    let mut buttons = (0..).zip(&template.buttons);
    at == "name"
        || buttons
            .any(|(place, button)| behind(button.kind).is_some() && at == of_button(place, "value"))
}

/// What the owner has to say about a button of this kind, and how long that may be.
fn behind(kind: ButtonKind) -> Option<(&'static str, usize)> {
    match kind {
        ButtonKind::Website => Some(("website URL", LONGEST_ADDRESS)),
        ButtonKind::PhoneNumber => Some(("phone number", LONGEST_PHONE)),
        _ => None,
    }
}

impl UseReady {
    /// The field for the words at `at`, with what is wrong in them.
    fn field(
        &mut self,
        label: impl Into<SharedString>,
        at: &str,
        make: impl FnOnce(&mut Window, &mut Context<FormText>) -> FormText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let words = self
            .template
            .as_ref()
            .and_then(|template| read(template, at));
        let bad = self.mistakes.is_bad(at);
        let (field, _) = self.fields.entry(at.to_string()).or_insert_with(|| {
            let field = cx.new(|cx| make(window, cx));
            let name = at.to_string();
            let heard = cx.subscribe(&field, move |this, _, event, cx| {
                this.field_said(&name, *event, cx);
            });
            (field, heard)
        });
        field.update(cx, |field, cx| {
            if let Some(words) = words.filter(|words| words != field.text(cx)) {
                field.set_text(&words, cx);
            }
            field.set_bad(bad, cx);
        });
        let cell = FormCell::new(label).mistakes(self.mistakes.at(at));
        cell.child(field.clone())
    }

    fn language(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<PickList> {
        let chosen = self.template.as_ref().map(|it| it.language.clone().into());
        let (list, _) = self.language.get_or_insert_with(|| {
            let choices = LANGUAGES.map(|(name, _)| PickChoice::new(name, name));
            let list = cx.new(|cx| {
                PickList::new(window, cx)
                    .with_no_none()
                    .with_choices(choices.to_vec())
                    .with_size(PickListSize::Tall)
                    .with_filter()
            });
            let heard = cx.subscribe(&list, |this, _, event: &PickListEvent, cx| {
                let template = this.template.as_mut();
                if let (PickListEvent::Picked(Some(key)), Some(template)) = (event, template) {
                    template.language = key.to_string();
                    this.look_for_name(cx);
                }
            });
            (list, heard)
        });
        list.update(cx, |list, cx| {
            if list.chosen() != chosen.as_deref() {
                list.set_chosen(chosen, cx);
            }
        });
        list.clone()
    }

    fn sections(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(template) = &self.template else {
            return Vec::new();
        };
        let buttons = (0..).zip(&template.buttons);
        let asked = buttons.filter_map(|(place, button)| {
            let (what, most) = behind(button.kind)?;
            Some((place, format!("{}, {what}", button.text), most))
        });
        let asked: Vec<(usize, String, usize)> = asked.collect();
        let make = |window: &mut Window, cx: &mut Context<FormText>| {
            FormText::with_input(window, cx, |input| {
                let input = input.with_max_length(LONGEST_NAME);
                input.with_letters(name_letter)
            })
            .count_to(LONGEST_NAME)
        };
        let name = self.field("Template name", "name", make, window, cx);
        let language = self.language(window, cx);
        let first = form_section(true, cx)
            .child(name)
            .child(FormCell::new("Language").child(language));
        let fields = asked.into_iter().map(|(place, label, most)| {
            let make = |window: &mut Window, cx: &mut Context<FormText>| {
                FormText::with_input(window, cx, |input| input.with_max_length(most))
            };
            let at = of_button(place, "value");
            self.field(label, &at, make, window, cx).columns(4)
        });
        let fields: Vec<FormCell> = fields.collect();
        let second = (!fields.is_empty()).then(|| form_section(false, cx).children(fields));
        [first].into_iter().chain(second).collect()
    }

    fn phone(&self, cx: &App) -> Div {
        let business = self.business.clone();
        let phone = self
            .template
            .as_ref()
            .map(|template| template_phone("use-ready-phone", business, template, None, cx));
        phone_side(div().size_full().children(phone), cx)
    }
}

impl PlaceView for UseReady {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let show = cx.listener(|this, _, _, cx| {
            this.first_wanted = true;
            cx.notify();
        });
        let to_fix = to_fix(self.mistakes.to_fix(), show, cx);
        let create = Button::new("create-template", "Create template")
            .working(self.making.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        to_fix
            .into_iter()
            .chain([create.into_any_element()])
            .collect()
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates) && self.making.is_none() {
            self.look_for_name(cx);
        }
        if news.parts.contains(&Part::Number) {
            self.read_business(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.making.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        let wrong = self.mistakes.first().map(|first| first.why.clone().into());
        first_why(&self.refused).or(wrong)
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for UseReady {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sections = self.sections(window, cx);
        self.follow_first(window, cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                form_page()
                    .children(notices(&self.refused))
                    .children(sections),
            )
            .child(self.phone(cx))
    }
}
