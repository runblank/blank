//! Making and changing a group of templates.

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, TemplateGroup, WhatsAppNews},
};
use blank_ui::{Button, icons};
use blank_whatsapp::{
    Refusal, SaveTemplateGroup,
    rules::template::{LONGEST_GROUP_NAME, LONGEST_GROUP_NOTE, check_group},
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::{pick::pick_template, shown::ShownTemplate};
use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey,
    links::{
        form::{Form, Progress},
        one::read_shown_name,
    },
    parts::{FormCell, FormText, ask, form_page, form_section, phone_side},
};

/// What the rules call the fields.
const NAME: &str = "name";
const NOTE: &str = "note";
const TEMPLATES: &str = "templates";

/// The form of a group.
pub struct TemplateGroupForm {
    frame: Frame,
    /// The name of the group that is changed. `None` makes a new one.
    was: Option<String>,
    /// All groups, once they were read.
    groups: Option<Vec<TemplateGroup>>,
    /// The templates in this one.
    pub(super) templates: Vec<TemplateKey>,
    /// The name customers see above a chat.
    business: SharedString,
    /// The one the phone shows.
    pub(super) shown: ShownTemplate,
    /// The name and the description. Made when the window first draws them.
    fields: Option<([Entity<FormText>; 2], [Subscription; 2])>,
    progress: Progress,
    reading: Option<Task<()>>,
    naming: Option<Task<()>>,
    choosing: Option<Subscription>,
}

impl TemplateGroupForm {
    /// A form for the group of this name, or for a new one with `templates` in it.
    pub fn new(
        group: Option<String>,
        templates: Vec<TemplateKey>,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            shown: ShownTemplate::new(&frame, cx),
            frame,
            was: group,
            groups: None,
            templates,
            fields: None,
            progress: Progress::default(),
            reading: None,
            naming: None,
            choosing: None,
            business: SharedString::default(),
        };
        this.naming = read_shown_name(&this.frame, None, cx, |this, name, cx| {
            this.business = name.into();
            cx.notify();
        });
        this.read(cx);
        this.show(this.templates.first().cloned(), cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppTemplateGroups, _>(
            &frame,
            Nothing {},
            cx,
            |this: &mut Self, groups, cx| {
                let first = this.groups.replace(groups).is_none();
                if first && this.was.is_some() {
                    this.open_old(cx);
                }
                this.check(cx);
            },
        );
    }

    /// Takes over what is in the group that is changed.
    fn open_old(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.old() else {
            return self.frame.back(cx);
        };
        let mut templates: Vec<TemplateKey> = Vec::new();
        // A template is in a group with all its languages.
        for (of, _) in &old.templates {
            if !templates.iter().any(|known| known.name == of.name) {
                templates.push(TemplateKey {
                    name: of.name.clone(),
                    language: of.language.clone(),
                });
            }
        }
        self.templates = templates;
        self.show(self.templates.first().cloned(), cx);
    }

    /// The group that is changed, as it is now.
    fn old(&self) -> Option<&TemplateGroup> {
        let was = self.was.as_ref()?;
        self.groups
            .iter()
            .flatten()
            .find(|group| group.name == *was)
    }

    /// The group that the template would leave for this one.
    pub(super) fn leaves(&self, template: &TemplateKey) -> Option<&str> {
        let mut others = self.groups.iter().flatten();
        let other = others.find(|group| {
            let inside = || {
                group
                    .templates
                    .iter()
                    .any(|(of, _)| of.name == template.name)
            };
            self.was.as_ref() != Some(&group.name) && inside()
        });
        other.map(|group| group.name.as_str())
    }

    /// Shows this template on the phone.
    pub(super) fn show(&mut self, template: Option<TemplateKey>, cx: &mut Context<Self>) {
        self.shown
            .show(&self.frame, template, |this| &mut this.shown, cx);
    }

    /// The templates are other ones.
    pub(super) fn templates_changed(&mut self, cx: &mut Context<Self>) {
        self.progress.mistakes.reached(TEMPLATES);
        self.check(cx);
    }

    /// Lets the person choose another template for the group.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let inside = self.templates.iter().map(|template| template.name.clone());
        let phone = (self.business.clone(), self.shown.pictures.clone());
        self.choosing = pick_template(
            &self.frame,
            phone,
            inside.collect(),
            |this: &mut Self, template, cx| {
                this.templates.push(template.clone());
                this.show(Some(template), cx);
                this.templates_changed(cx);
            },
            window,
            cx,
        );
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.old();
        if self.was.is_some() && old.is_none() {
            return;
        }
        let start = old.map(|old| (old.name.clone(), old.about.clone()));
        let (name, note) = start.unwrap_or_default();
        let mut field = |text: String, max: usize| {
            cx.new(|cx| {
                let mut field = FormText::counted(max, window, cx);
                field.set_text(&text, cx);
                field
            })
        };
        let fields = [
            field(name, LONGEST_GROUP_NAME),
            field(note, LONGEST_GROUP_NOTE),
        ];
        let hear = |at: &'static str, field: &Entity<FormText>, cx: &mut Context<Self>| {
            cx.subscribe(field, move |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(at, filled, *event, cx);
            })
        };
        let heard = [hear(NAME, &fields[0], cx), hear(NOTE, &fields[1], cx)];
        self.fields = Some((fields, heard));
        self.check(cx);
    }
}

impl Form for TemplateGroupForm {
    type Saves = SaveTemplateGroup;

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
        let now = self.filled(cx);
        let name = now.name.to_lowercase();
        let taken = self.groups.iter().flatten().any(|group| {
            self.was.as_ref() != Some(&group.name) && group.name.to_lowercase() == name
        });
        check_group(&now, taken)
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        let ([title, note], _) = self.fields.as_ref()?;
        match name {
            NAME => Some(title.focus_handle(cx)),
            NOTE => Some(note.focus_handle(cx)),
            _ => None,
        }
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            for (field, at) in fields.iter().zip([NAME, NOTE]) {
                let bad = self.progress.mistakes.is_bad(at);
                field.update(cx, |field, cx| field.set_bad(bad, cx));
            }
        }
    }

    fn filled(&self, cx: &App) -> SaveTemplateGroup {
        let text = |at: usize| {
            let fields = self.fields.as_ref();
            fields.map_or("", |(fields, _)| fields[at].read(cx).text(cx).trim())
        };
        let templates = self.templates.iter().map(|template| template.name.clone());
        SaveTemplateGroup {
            name: text(0).to_string(),
            note: text(1).to_string(),
            templates: templates.collect(),
            was: self.was.clone(),
        }
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        let name = self.filled(cx).name;
        self.frame.back(cx);
        self.frame.open(Place::TemplateGroup { name }, cx);
    }
}

impl PlaceView for TemplateGroupForm {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let words = match self.was {
            Some(_) => "Save",
            None => "Create group",
        };
        self.save_button(words, false, cx)
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates) {
            self.read(cx);
        }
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

impl Render for TemplateGroupForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some(([name, note], _)) = &self.fields else {
            return row;
        };
        let mistakes = &self.progress.mistakes;
        let phone = self.shown.phone("group-phone", self.business.clone(), cx);
        let cell = |label, at| FormCell::new(label).columns(4).mistakes(mistakes.at(at));
        let about = form_section(true, cx)
            .child(cell("Name", NAME).child(name.clone()))
            .child(cell("Description", NOTE).optional().child(note.clone()));
        let add = Button::new("add-template", "Add template")
            .plain()
            .icon(icons::PLUS)
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let templates = form_section(false, cx).child(
            cell("Templates", TEMPLATES)
                .child(self.rows(cx))
                .child(div().flex().mt(px(10.0)).child(add)),
        );
        row.child(form_page().child(about).child(templates))
            .child(phone_side(phone, cx))
    }
}
